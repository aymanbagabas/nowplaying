//! Artwork downloads, for players that give only a web address.

use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig};

use crate::Result;

/// The largest artwork that `now` downloads, in bytes.
const MAX_ARTWORK: u64 = 32 << 20;

/// Downloads the image at `url`, through the proxy that the environment
/// gives, and returns its type and data. ureq follows up to 10 redirects.
pub(crate) fn download(url: &str) -> Result<(String, Vec<u8>)> {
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
    let mime = image_type(&data, declared.as_deref()).map_err(|err| failed(url, err))?;
    Ok((mime, data))
}

/// Gives the image type of a response, and refuses a response that is not
/// an image, such as a web page. The type that the data shows wins over the
/// type that the server declares, because servers often declare none or a
/// wrong one.
fn image_type(data: &[u8], declared: Option<&str>) -> std::result::Result<String, String> {
    if data.is_empty() {
        return Err("the response is empty".into());
    }
    if let Some(mime) = sniff(data) {
        return Ok(mime.into());
    }
    let declared = declared
        .map(|m| m.split(';').next().unwrap_or("").trim())
        .filter(|m| !m.is_empty());
    let image = declared
        .and_then(|m| m.get(..6))
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("image/"));
    match declared {
        Some(mime) if image => Ok(mime.to_ascii_lowercase()),
        _ => Err(format!(
            "the response is not an image ({})",
            declared.unwrap_or("unknown type")
        )),
    }
}

/// Gives the type of PNG, JPEG, GIF, WebP and BMP data.
fn sniff(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        return Some("image/webp");
    }
    [
        (&b"\x89PNG"[..], "image/png"),
        (b"\xFF\xD8\xFF", "image/jpeg"),
        (b"GIF8", "image/gif"),
        (b"BM", "image/bmp"),
    ]
    .into_iter()
    .find_map(|(magic, mime)| data.starts_with(magic).then_some(mime))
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
        let ok = |data: &[u8], declared| image_type(data, declared).ok();
        assert_eq!(
            ok(&[0xFF, 0xD8, 0xFF], Some("text/html")).as_deref(),
            Some("image/jpeg")
        );
        assert_eq!(
            ok(b"RIFF\0\0\0\0WEBPVP8", None).as_deref(),
            Some("image/webp")
        );
        assert_eq!(
            ok(b"\0\0", Some("Image/AVIF; q=1")).as_deref(),
            Some("image/avif")
        );
        assert!(image_type(b"<html>err</html>", Some("text/html")).is_err());
        assert!(image_type(b"\0\0", None).is_err());
        assert!(image_type(b"", Some("image/png")).is_err());
    }

    #[test]
    fn only_web_addresses_are_downloaded() {
        assert!(is_web("https://a/b.jpg"));
        assert!(is_web("HTTP://a/b.jpg"));
        assert!(!is_web("file:///a.jpg"));
        assert!(!is_web("httpx://a"));
    }
}
