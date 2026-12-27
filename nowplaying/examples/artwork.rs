//! Saves the artwork of the current player to a file, and downloads it when
//! the player gives only a web address.
//!
//! Run it with
//! `cargo run -p nowplaying --features http --example artwork -- cover.jpg`.
//! Add a proxy address, such as `socks5://127.0.0.1:1080`, as a second
//! argument to download through it.

use nowplaying::{Artwork, Client, Proxy};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: artwork FILE [PROXY]")?;

    let mut builder = Client::builder();
    if let Some(proxy) = args.next() {
        builder = builder.proxy(Proxy::new(&proxy)?.no_proxy("localhost"));
    }
    let client = builder.build()?;

    let player = client.current()?.ok_or("no media player is active")?;
    match player.artwork()? {
        Some(Artwork::Bytes { mime, data }) => {
            std::fs::write(&path, &data)?;
            let mime = mime.as_deref().unwrap_or("unknown type");
            println!(
                "{}: wrote {} bytes of {mime} to {path}",
                player.id(),
                data.len()
            );
        }
        Some(Artwork::Url(url)) => println!("{}: the artwork is at {url}", player.id()),
        Some(_) => println!("{}: unknown artwork kind", player.id()),
        None => println!("{}: no artwork", player.id()),
    }
    Ok(())
}
