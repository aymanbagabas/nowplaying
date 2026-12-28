//! Saves the artwork of the current player to a file. When the player gives
//! only an address, such as a web address, it prints the address.
//!
//! Run it with `cargo run -p nowplaying-rs --example artwork -- cover.jpg`.

use nowplaying::{Artwork, Client};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: artwork FILE")?;

    let client = Client::new()?;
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
