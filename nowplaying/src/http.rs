//! Artwork downloads, for players that give only a web address.

use std::fmt;
use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig};

use crate::{Artwork, Error, MAX_ARTWORK, Result};

/// The longest time that one download can take, with redirects.
const TIMEOUT: Duration = Duration::from_secs(30);

/// A proxy for artwork downloads.
///
/// ```
/// # fn main() -> nowplaying::Result<()> {
/// let proxy = nowplaying::Proxy::new("socks5://user:secret@proxy.example:1080")?
///     .no_proxy("localhost")
///     .no_proxy(".internal.example");
/// let client = nowplaying::Client::builder().proxy(proxy);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Proxy {
    proxy: ureq::Proxy,
    no_proxy: Vec<String>,
}

impl Proxy {
    /// Parses a proxy address of the form `scheme://user:password@host:port`.
    ///
    /// The scheme is `http` (the default), `https`, `socks4`, `socks4a`,
    /// `socks5` or `socks`. Percent-encode the user name and the password.
    pub fn new(url: &str) -> Result<Self> {
        let proxy = ureq::Proxy::new(url).map_err(invalid)?;
        Ok(Self {
            proxy,
            no_proxy: Vec::new(),
        })
    }

    /// Connects directly, without the proxy, to the hosts that match
    /// `pattern`: `example.com` matches only that host, `.example.com` and
    /// `*.example.com` match its subdomains, and `*` matches every host.
    pub fn no_proxy(mut self, pattern: &str) -> Self {
        self.no_proxy.push(pattern.to_owned());
        self
    }

    fn build(&self) -> Result<ureq::Proxy> {
        if self.no_proxy.is_empty() {
            return Ok(self.proxy.clone());
        }
        let p = &self.proxy;
        let mut builder = ureq::Proxy::builder(p.protocol())
            .host(p.host())
            .port(p.port());
        if let Some(user) = p.username() {
            builder = builder.username(user);
        }
        if let Some(password) = p.password() {
            builder = builder.password(password);
        }
        for pattern in &self.no_proxy {
            builder = builder.no_proxy(pattern);
        }
        builder.build().map_err(invalid)
    }
}

/// Hides the password.
impl fmt::Debug for Proxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let p = &self.proxy;
        f.debug_struct("Proxy")
            .field("protocol", &p.protocol())
            .field("host", &p.host())
            .field("port", &p.port())
            .field("username", &p.username())
            .field("no_proxy", &self.no_proxy)
            .finish()
    }
}

/// The address can hold a password, so the message leaves it out.
fn invalid(err: ureq::Error) -> Error {
    Error::InvalidProxy(err.to_string())
}

/// Sends the downloads. Players share the agent of their client.
#[derive(Clone)]
pub(crate) struct Agent(ureq::Agent);

impl Agent {
    pub fn new(proxy: Option<&Proxy>) -> Result<Self> {
        let config = ureq::Agent::config_builder()
            .proxy(proxy.map(Proxy::build).transpose()?)
            // Use the certificates of the system, which can include the root
            // certificate of a company proxy.
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .timeout_global(Some(TIMEOUT))
            .user_agent(concat!("nowplaying/", env!("CARGO_PKG_VERSION")))
            .build();
        Ok(Self(config.into()))
    }

    pub fn download(&self, url: &str) -> Result<Artwork> {
        let mut response = self.0.get(url).call().map_err(|err| failed(url, err))?;
        let declared = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let data = response
            .body_mut()
            .with_config()
            .limit(MAX_ARTWORK)
            .read_to_vec()
            .map_err(|err| failed(url, err))?;
        Ok(Artwork::bytes(data, declared.as_deref()))
    }
}

fn failed(url: &str, err: ureq::Error) -> Error {
    Error::Artwork(format!("{url}: {err}").into())
}

pub(crate) fn is_web(url: &str) -> bool {
    let scheme = url.split_once(':').map_or("", |(s, _)| s);
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_keeps_its_address_with_no_proxy_patterns() {
        for url in [
            "proxy.example:3128",
            "http://user:p%40ss@proxy.example:8080",
            "socks5://user:secret@127.0.0.1:1080",
            "socks4a://[::1]:1080",
        ] {
            let plain = Proxy::new(url).unwrap();
            let built = plain.clone().no_proxy("localhost").build().unwrap();
            let original = plain.build().unwrap();
            assert_eq!(built.uri(), original.uri(), "{url}");
            assert_eq!(built.password(), original.password(), "{url}");
            assert!(built.is_no_proxy(&"http://localhost/".parse().unwrap()));
        }
    }

    #[test]
    fn invalid_proxy_hides_the_address() {
        let err = Proxy::new("ftp://user:secret@host").unwrap_err();
        assert!(matches!(err, Error::InvalidProxy(_)));
        assert!(!err.to_string().contains("secret"));
    }

    #[test]
    fn debug_hides_the_password() {
        let proxy = Proxy::new("http://user:secret@host:1").unwrap();
        assert!(!format!("{proxy:?}").contains("secret"));
    }

    #[test]
    fn only_web_addresses_are_downloaded() {
        assert!(is_web("https://a/b.jpg"));
        assert!(is_web("HTTP://a/b.jpg"));
        assert!(!is_web("file:///a.jpg"));
        assert!(!is_web("httpx://a"));
    }
}
