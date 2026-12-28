//! Artwork downloads, for players that give only a web address.

use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig};

use crate::Result;

/// The largest artwork that `now` downloads, in bytes.
const MAX_ARTWORK: u64 = 32 << 20;

/// Downloads the image at `url`, through the proxy that the environment
/// gives. ureq follows up to 10 redirects.
pub(crate) fn download(url: &str) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(ureq::Proxy::try_from_env())
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!("now/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|err| failed(url, err))?;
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
    image_only(&data, declared.as_deref()).map_err(|err| failed(url, err))?;
    Ok(data)
}

/// Refuses a response that is not an image, such as a web page. The type
/// that the data shows wins over the type that the server declares, because
/// servers often declare none or a wrong one.
fn image_only(data: &[u8], declared: Option<&str>) -> std::result::Result<(), String> {
    if data.is_empty() {
        return Err("the response is empty".into());
    }
    if sniff(data) {
        return Ok(());
    }
    let declared = declared
        .map(|m| m.split(';').next().unwrap_or("").trim())
        .filter(|m| !m.is_empty());
    let image = declared
        .and_then(|m| m.get(..6))
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("image/"));
    if !image {
        let kind = declared.unwrap_or("unknown type");
        return Err(format!("the response is not an image ({kind})"));
    }
    Ok(())
}

/// Tells whether the data starts like a PNG, JPEG, GIF, WebP or BMP image.
fn sniff(data: &[u8]) -> bool {
    let webp = data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP");
    webp || [&b"\x89PNG"[..], b"\xFF\xD8\xFF", b"GIF8", b"BM"]
        .iter()
        .any(|magic| data.starts_with(magic))
}

/// Tells whether `url` is an `http` or `https` address.
pub(crate) fn is_web(url: &str) -> bool {
    let scheme = url.split_once(':').map_or("", |(s, _)| s);
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

fn failed(url: &str, err: impl std::fmt::Display) -> Box<dyn std::error::Error> {
    format!("cannot read the artwork: {url}: {err}").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_images_are_artwork() {
        assert!(image_only(&[0xFF, 0xD8, 0xFF], Some("text/html")).is_ok());
        assert!(image_only(b"RIFF\0\0\0\0WEBPVP8", None).is_ok());
        assert!(image_only(b"\0\0", Some("Image/AVIF; q=1")).is_ok());
        assert!(image_only(b"<html>err</html>", Some("text/html")).is_err());
        assert!(image_only(b"\0\0", None).is_err());
        assert!(image_only(b"", Some("image/png")).is_err());
    }

    #[test]
    fn only_web_addresses_are_downloaded() {
        assert!(is_web("https://a/b.jpg"));
        assert!(is_web("HTTP://a/b.jpg"));
        assert!(!is_web("file:///a.jpg"));
        assert!(!is_web("httpx://a"));
    }
}
