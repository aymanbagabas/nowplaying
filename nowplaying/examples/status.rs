//! Prints every media player, marks the current one, and shows its track.
//!
//! Run it with `cargo run -p nowplaying --example status`. Pass `toggle` to
//! also toggle play and pause on the current player.

use nowplaying::Client;

fn main() -> nowplaying::Result<()> {
    let client = Client::new()?;
    let players = client.players()?;

    for player in &players {
        let status = player.status()?;
        let mark = if player.is_current() { '*' } else { ' ' };
        println!("{mark} {} [{}]", player.id(), status.playback);
    }

    let Some(player) = players.into_iter().find(|p| p.is_current()) else {
        println!("no media player is active");
        return Ok(());
    };
    let status = player.status()?;
    let meta = &status.metadata;
    println!();
    println!("title:    {}", meta.title.as_deref().unwrap_or("-"));
    println!("artist:   {}", meta.artist.as_deref().unwrap_or("-"));
    println!("album:    {}", meta.album.as_deref().unwrap_or("-"));
    println!("position: {:?} of {:?}", status.position, meta.duration);
    println!("can seek: {}", status.capabilities.seek);

    if std::env::args().nth(1).as_deref() == Some("toggle") {
        player.toggle()?;
        println!("sent toggle");
    }
    Ok(())
}
