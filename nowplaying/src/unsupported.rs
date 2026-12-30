use std::time::Duration;

use crate::watch::Sink;
use crate::{Artwork, Command, Error, Result, Status};

pub(crate) struct Client;

impl Client {
    pub fn new() -> Result<Self> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn players(&self) -> Result<Vec<Player>> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn current(&self, _: &[Player]) -> Result<Option<usize>> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn is_current(&self, _: &Player) -> Result<bool> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn watch(&self, _: Sink<()>) -> Result<Watch> {
        Err(Error::UnsupportedPlatform)
    }
}

pub(crate) struct Watch;

pub(crate) struct Player;

impl Player {
    pub fn app(&self) -> &str {
        ""
    }

    pub fn status(&self) -> Result<Status> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn artwork(&self) -> Result<Option<Artwork>> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn command(&self, _: Command) -> Result<()> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn set_position(&self, _: Duration) -> Result<()> {
        Err(Error::UnsupportedPlatform)
    }
}
