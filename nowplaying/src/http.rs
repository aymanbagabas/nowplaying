//! Artwork downloads, for players that give only a web address.

use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig};
use url::Url;

use crate::{Artwork, Error, MAX_ARTWORK, Proxy, Result};

/// The longest time that one request can take.
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 10;

/// Sends the downloads. Players share the agent of their client.
#[derive(Clone)]
pub(crate) struct Agent {
    direct: ureq::Agent,
    proxied: Option<(ureq::Agent, Proxy)>,
}

impl Agent {
    pub fn new(proxy: Option<&Proxy>) -> Result<Self> {
        let agent = |proxy: Option<ureq::Proxy>| -> ureq::Agent {
            ureq::Agent::config_builder()
                .proxy(proxy)
                // The download follows redirects itself, so that each host
                // gets the route that the no-proxy rules give it.
                .max_redirects(0)
                .tls_config(
                    TlsConfig::builder()
                        .root_certs(RootCerts::PlatformVerifier)
                        .build(),
                )
                .timeout_global(Some(TIMEOUT))
                .user_agent(concat!("nowplaying/", env!("CARGO_PKG_VERSION")))
                .build()
                .into()
        };
        Ok(Self {
            direct: agent(None),
            proxied: proxy.map(|p| (agent(Some(p.proxy.clone())), p.clone())),
        })
    }

    fn route(&self, url: &Url) -> &ureq::Agent {
        let host = url.host_str().unwrap_or("");
        let port = url.port_or_known_default().unwrap_or(80);
        match &self.proxied {
            Some((agent, proxy)) if !proxy.bypass(host, port) => agent,
            _ => &self.direct,
        }
    }

    pub fn download(&self, url: &str) -> Result<Artwork> {
        let mut current =
            Url::parse(url).map_err(|err| Error::Artwork(format!("{url}: {err}").into()))?;
        for _ in 0..=MAX_REDIRECTS {
            let mut response = self
                .route(&current)
                .get(current.as_str())
                .call()
                .map_err(|err| failed(url, err))?;
            if response.status().is_redirection() {
                current = response
                    .headers()
                    .get("location")
                    .and_then(|v| resolve(&current, &String::from_utf8_lossy(v.as_bytes())))
                    .ok_or_else(|| {
                        Error::Artwork(format!("{url}: a redirect without a valid location").into())
                    })?;
                continue;
            }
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
            return image_only(url, Artwork::bytes(data, declared.as_deref()));
        }
        Err(Error::Artwork(format!("{url}: too many redirects").into()))
    }
}

/// Resolves a `Location` header against the address that gave it. Only web
/// addresses are followed.
fn resolve(base: &Url, location: &str) -> Option<Url> {
    let mut url = base.join(location.trim()).ok()?;
    url.set_fragment(None);
    matches!(url.scheme(), "http" | "https").then_some(url)
}
/// Refuses a response that is not an image, such as a web page.
fn image_only(url: &str, artwork: Artwork) -> Result<Artwork> {
    let Artwork::Bytes { mime, data } = &artwork else {
        return Ok(artwork);
    };
    if data.is_empty() {
        return Err(Error::Artwork(
            format!("{url}: the response is empty").into(),
        ));
    }
    let image = mime
        .as_deref()
        .and_then(|m| m.get(..6))
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("image/"));
    if !image {
        let kind = mime.as_deref().unwrap_or("unknown type");
        return Err(Error::Artwork(
            format!("{url}: the response is not an image ({kind})").into(),
        ));
    }
    Ok(artwork)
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
    fn redirects_resolve_against_the_base() {
        let base = Url::parse("https://a.test:8443/img/x.jpg?q=1").unwrap();
        let get = |loc| resolve(&base, loc).map(String::from);
        assert_eq!(
            get("?v=2").as_deref(),
            Some("https://a.test:8443/img/x.jpg?v=2")
        );
        assert_eq!(
            get("../top.png").as_deref(),
            Some("https://a.test:8443/top.png")
        );
        assert_eq!(
            get("#x").as_deref(),
            Some("https://a.test:8443/img/x.jpg?q=1")
        );
        assert_eq!(
            get("/a b.png").as_deref(),
            Some("https://a.test:8443/a%20b.png")
        );
        assert_eq!(
            get("/café.png").as_deref(),
            Some("https://a.test:8443/caf%C3%A9.png")
        );
        assert_eq!(get("HTTP://b.test/y").as_deref(), Some("http://b.test/y"));
        assert_eq!(get("//c.test/z").as_deref(), Some("https://c.test/z"));
        assert_eq!(
            get("/root.png").as_deref(),
            Some("https://a.test:8443/root.png")
        );
        assert_eq!(
            get("next.png").as_deref(),
            Some("https://a.test:8443/img/next.png")
        );
        assert_eq!(get("file:///etc/passwd"), None);
        assert_eq!(get("ftp://x/y"), None);
    }

    #[test]
    fn invalid_proxy_hides_the_address() {
        let err = Proxy::new("ftp://user:secret@host").unwrap_err();
        assert!(matches!(err, Error::InvalidProxy(_)));
        assert!(!err.to_string().contains("secret"));
    }

    #[test]
    fn only_images_are_artwork() {
        let get = |data: &[u8], declared| image_only("u", Artwork::bytes(data.to_vec(), declared));
        assert!(get(&[0xFF, 0xD8, 0xFF], Some("text/html")).is_ok());
        assert!(get(b"\0\0", Some("Image/AVIF")).is_ok());
        assert!(get(b"<html>err</html>", Some("text/html")).is_err());
        assert!(get(b"\0\0", None).is_err());
        assert!(get(b"", Some("image/png")).is_err());
    }

    #[test]
    fn only_web_addresses_are_downloaded() {
        assert!(is_web("https://a/b.jpg"));
        assert!(is_web("HTTP://a/b.jpg"));
        assert!(!is_web("file:///a.jpg"));
        assert!(!is_web("httpx://a"));
    }
}
