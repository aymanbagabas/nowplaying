//! Prints a line for each change to the media players, until Ctrl-C.
//!
//! Run it with `cargo run -p nowplaying-rs --example watch`. Then play, pause or
//! seek in a player, or start or close one.

use nowplaying::{Client, Event};

fn main() -> nowplaying::Result<()> {
    let client = Client::new()?;
    for event in client.watch()? {
        match event? {
            Event::Changed { id, status } => {
                let title = status.metadata.title.as_deref().unwrap_or("-");
                let position = status.position.map(|p| p.as_secs());
                println!(
                    "changed {id}: {} {title} at {position:?} s",
                    status.playback
                );
            }
            Event::Removed { id } => println!("removed {id}"),
            Event::Current(id) => println!("current {}", id.as_deref().unwrap_or("none")),
            other => println!("{other:?}"),
        }
    }
    Ok(())
}
