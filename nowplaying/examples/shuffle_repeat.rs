//! Shows the shuffle and repeat modes of the current player, and sets them.
//!
//! Run it with `cargo run -p nowplaying-rs --example shuffle_repeat` to only
//! read the modes. Pass a shuffle mode and a repeat mode to set them on the
//! current player, for example `-- on list`. The shuffle mode is `on` or
//! `off`, and the repeat mode is `off`, `track`, or `list`.

use nowplaying::{Client, Repeat};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let wanted = match args.as_slice() {
        [] => None,
        [shuffle, repeat] => Some((shuffle_mode(shuffle)?, repeat_mode(repeat)?)),
        _ => return Err("give no arguments, or a shuffle mode and a repeat mode".into()),
    };

    let client = Client::new()?;
    let Some(player) = client.current()? else {
        println!("no media player is active");
        return Ok(());
    };
    let status = player.status()?;
    println!("player:      {}", player.id());
    println!("shuffle:     {:?}", status.shuffle);
    println!("repeat:      {:?}", status.repeat);
    println!("can shuffle: {}", status.capabilities.shuffle);
    println!("can repeat:  {}", status.capabilities.repeat);

    if let Some((shuffle, repeat)) = wanted {
        player.set_shuffle(shuffle)?;
        player.set_repeat(repeat)?;
        println!("set shuffle {shuffle} and repeat {repeat}");
    }
    Ok(())
}

fn shuffle_mode(arg: &str) -> Result<bool, String> {
    match arg {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("unknown shuffle mode {arg:?}: use on or off")),
    }
}

fn repeat_mode(arg: &str) -> Result<Repeat, String> {
    match arg {
        "off" => Ok(Repeat::Off),
        "track" => Ok(Repeat::Track),
        "list" => Ok(Repeat::List),
        _ => Err(format!(
            "unknown repeat mode {arg:?}: use off, track, or list"
        )),
    }
}
