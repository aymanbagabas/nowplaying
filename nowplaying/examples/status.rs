//! Prints every media player, marks the current one, and shows its track.
//!
//! Run it with `cargo run -p nowplaying-rs --example status`. Pass `toggle` to
//! also toggle play and pause on the current player.

use nowplaying::{Artwork, Client};

fn main() -> nowplaying::Result<()> {
    let client = Client::new()?;

    let current = client.current()?;
    for player in client.players()? {
        let status = player.status()?;
        let is_current = current.as_ref().is_some_and(|c| c.id() == player.id());
        let mark = if is_current { '*' } else { ' ' };
        println!("{mark} {} [{}]", player.id(), status.playback);
    }

    let Some(player) = current else {
        println!("no media player is active");
        return Ok(());
    };
    let status = player.status()?;
    let meta = &status.metadata;
    println!();
    println!("title:    {}", meta.title.as_deref().unwrap_or("-"));
    println!("artist:   {}", meta.artist.as_deref().unwrap_or("-"));
    println!("album:    {}", meta.album.as_deref().unwrap_or("-"));
    println!(
        "track:    {:?} of {:?}",
        meta.track_number, meta.track_count
    );
    println!("genres:   {}", meta.genres.join(", "));
    println!("composer: {}", meta.composers.join(", "));
    println!("type:     {:?}", meta.media_type);
    println!("position: {:?} of {:?}", status.position, meta.duration);
    println!("shuffle:  {:?}", status.shuffle);
    println!("repeat:   {:?}", status.repeat);
    println!("rate:     {:?}", status.rate);
    println!("can seek: {}", status.capabilities.seek);
    match player.artwork()? {
        Some(Artwork::Bytes { mime, data }) => {
            let mime = mime.as_deref().unwrap_or("unknown type");
            println!("artwork:  {mime}, {} bytes", data.len());
        }
        Some(Artwork::Url(url)) => println!("artwork:  {url}"),
        Some(_) => println!("artwork:  (unknown kind)"),
        None => println!("artwork:  -"),
    }

    if std::env::args().nth(1).as_deref() == Some("toggle") {
        player.toggle()?;
        println!("sent toggle");
    }
    Ok(())
}
