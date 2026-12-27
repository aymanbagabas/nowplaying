//! The proxy for artwork downloads, and its no-proxy rules.

use std::fmt;
use std::net::IpAddr;

use crate::Result;

/// A proxy for artwork downloads.
///
/// Only MPRIS players give artwork as a web address, so the proxy has no
/// effect on Windows and macOS, and there the address is not checked.
///
/// ```
/// # fn main() -> nowplaying::Result<()> {
/// let proxy = nowplaying::Proxy::new("socks5://user:secret@proxy.example:1080")?
///     .no_proxy("localhost")
///     .no_proxy("internal.example")
///     .no_proxy("10.0.0.0/8");
/// let client = nowplaying::Client::builder().proxy(proxy);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Proxy {
    #[cfg(mpris)]
    pub(crate) proxy: ureq::Proxy,
    url: String,
    no_proxy: Vec<String>,
    rules: Vec<Rule>,
}

impl Proxy {
    /// Parses a proxy address of the form `scheme://user:password@host:port`.
    ///
    /// The scheme is `http` (the default), `https`, `socks4`, `socks4a`,
    /// `socks5`, `socks` (the same as `socks5`) or `socks5h`, where the proxy
    /// finds the IP address of the host. Percent-encode the user name and the
    /// password.
    pub fn new(url: &str) -> Result<Self> {
        Ok(Self {
            #[cfg(mpris)]
            // The message leaves out the address, which can hold a password.
            proxy: ureq::Proxy::new(url)
                .map_err(|err| crate::Error::InvalidProxy(err.to_string()))?,
            url: url.to_owned(),
            no_proxy: Vec::new(),
            rules: Vec::new(),
        })
    }

    /// Connects directly, without the proxy, to the hosts that match
    /// `pattern`, with the rules of the `NO_PROXY` variable in curl:
    ///
    /// - `example.com`, `.example.com` and `*.example.com` match the domain
    ///   and its subdomains.
    /// - `192.168.1.10` and `::1` match one address, and `10.0.0.0/8` and
    ///   `fd00::/8` match a range.
    /// - `example.com:8080` and `[::1]:8080` match one port only.
    /// - `*` matches every host.
    ///
    /// A pattern that is not valid is ignored.
    pub fn no_proxy(mut self, pattern: &str) -> Self {
        if let Some(rule) = Rule::parse(pattern) {
            self.no_proxy.push(pattern.trim().to_owned());
            self.rules.push(rule);
        }
        self
    }

    #[cfg_attr(not(mpris), allow(dead_code))]
    pub(crate) fn bypass(&self, host: &str, port: u16) -> bool {
        self.rules.iter().any(|rule| rule.matches(host, port))
    }
}

/// Hides the password.
impl fmt::Debug for Proxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Proxy")
            .field("url", &redact(&self.url))
            .field("no_proxy", &self.no_proxy)
            .finish()
    }
}

/// Replaces the password in `scheme://user:password@host` with `***`. The
/// password can hold an unencoded `/` or `@`, so the user part runs to the
/// last `@`; a path with an `@` only hides more of the address.
fn redact(url: &str) -> String {
    let start = url.find("://").map_or(0, |i| i + 3);
    match url[start..].rfind('@') {
        Some(at) => {
            let userinfo = &url[start..start + at];
            let (user, password) = match userinfo.split_once(':') {
                Some((user, _)) => (user, ":***"),
                None => (userinfo, ""),
            };
            format!("{}{user}{password}{}", &url[..start], &url[start + at..])
        }
        None => url.to_owned(),
    }
}

/// One `NO_PROXY` entry.
#[derive(Debug, Clone, PartialEq)]
enum Rule {
    All,
    Domain {
        name: String,
        port: Option<u16>,
    },
    Network {
        addr: IpAddr,
        bits: u8,
        port: Option<u16>,
    },
}

impl Rule {
    fn parse(pattern: &str) -> Option<Self> {
        let pattern = pattern.trim().to_ascii_lowercase();
        if pattern == "*" {
            return Some(Rule::All);
        }
        if let Some((addr, bits)) = pattern.split_once('/') {
            let addr: IpAddr = unbracket(addr).parse().ok()?;
            let max = if addr.is_ipv4() { 32 } else { 128 };
            let bits = bits.parse().ok().filter(|&b| b <= max)?;
            return Some(Rule::Network {
                addr,
                bits,
                port: None,
            });
        }
        let (host, port) = split_port(&pattern)?;
        if let Ok(addr) = host.parse::<IpAddr>() {
            let bits = if addr.is_ipv4() { 32 } else { 128 };
            return Some(Rule::Network { addr, bits, port });
        }
        let name = host.trim_start_matches('*').trim_matches('.');
        (!name.is_empty()).then(|| Rule::Domain {
            name: ascii_domain(name),
            port,
        })
    }

    fn matches(&self, host: &str, port: u16) -> bool {
        let host = unbracket(host).trim_end_matches('.').to_ascii_lowercase();
        match self {
            Rule::All => true,
            Rule::Domain { name, port: p } => {
                p.is_none_or(|p| p == port)
                    && (host == *name
                        || host
                            .strip_suffix(name.as_str())
                            .is_some_and(|rest| rest.ends_with('.')))
            }
            Rule::Network {
                addr,
                bits,
                port: p,
            } => {
                p.is_none_or(|p| p == port)
                    && host
                        .parse::<IpAddr>()
                        .is_ok_and(|ip| in_network(ip, *addr, *bits))
            }
        }
    }
}

/// Gives the punycode form of a non-ASCII domain, because the url crate
/// gives the host of a download in that form.
#[cfg(mpris)]
fn ascii_domain(name: &str) -> String {
    match url::Host::parse(name) {
        Ok(url::Host::Domain(ascii)) => ascii,
        _ => name.to_owned(),
    }
}

#[cfg(not(mpris))]
fn ascii_domain(name: &str) -> String {
    name.to_owned()
}

fn unbracket(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host)
}

/// Splits `host:port`, `[v6]:port`, `[v6]`, a bare IPv6 address or a host.
fn split_port(s: &str) -> Option<(&str, Option<u16>)> {
    if let Some(rest) = s.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        return match after.strip_prefix(':') {
            Some(port) => Some((host, Some(port.parse().ok()?))),
            None if after.is_empty() => Some((host, None)),
            None => None,
        };
    }
    match s.split_once(':') {
        Some((host, port)) if !port.contains(':') => Some((host, Some(port.parse().ok()?))),
        _ => Some((s, None)),
    }
}

fn in_network(ip: IpAddr, net: IpAddr, bits: u8) -> bool {
    let (ip, net, width) = match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(b)) => (u128::from(a.to_bits()), u128::from(b.to_bits()), 32),
        (IpAddr::V6(a), IpAddr::V6(b)) => (a.to_bits(), b.to_bits(), 128),
        _ => return false,
    };
    let shift = width - u32::from(bits);
    shift >= width || (ip >> shift) == (net >> shift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_proxy_follows_curl() {
        let proxy = [
            "example.com",
            ".dot.test",
            "*.star.test",
            "10.0.0.0/8",
            "[::1]:8080",
            "host:81",
            "192.168.1.5",
            "fd00::/8",
            "bad/99",
            "",
        ]
        .into_iter()
        .fold(Proxy::new("http://proxy:3128").unwrap(), Proxy::no_proxy);
        let bypass = |host, port| proxy.bypass(host, port);
        assert!(bypass("example.com", 443));
        assert!(bypass("img.EXAMPLE.com.", 443));
        assert!(!bypass("badexample.com", 443));
        assert!(bypass("dot.test", 80) && bypass("a.dot.test", 80));
        assert!(bypass("a.star.test", 80));
        assert!(bypass("10.200.1.1", 80) && !bypass("11.0.0.1", 80));
        assert!(bypass("[::1]", 8080) && !bypass("[::1]", 80));
        assert!(bypass("host", 81) && !bypass("host", 80));
        assert!(bypass("192.168.1.5", 80) && !bypass("192.168.1.6", 80));
        assert!(bypass("[fd12::1]", 443) && !bypass("[fe80::1]", 443));
        assert_eq!(proxy.no_proxy.len(), 8);
        assert!(
            Proxy::new("http://p")
                .unwrap()
                .no_proxy("*")
                .bypass("any", 1)
        );
    }

    #[cfg(mpris)]
    #[test]
    fn no_proxy_matches_unicode_domains() {
        let proxy = Proxy::new("http://p:1").unwrap().no_proxy("BÜCHER.example");
        assert!(proxy.bypass("xn--bcher-kva.example", 80));
        assert!(proxy.bypass("shop.xn--bcher-kva.example", 80));
        assert!(!proxy.bypass("bucher.example", 80));
    }

    #[test]
    fn debug_hides_the_password() {
        for url in ["http://user:secret@host:1", "socks5://u:p@ss:secret@host"] {
            let shown = format!("{:?}", Proxy::new(url).unwrap());
            assert!(!shown.contains("secret"), "{shown}");
        }
        assert_eq!(redact("http://user:pa/ss@h:1"), "http://user:***@h:1");
        assert_eq!(redact("user:pw@h:1"), "user:***@h:1");
        assert_eq!(redact("h:1"), "h:1");
    }
}
