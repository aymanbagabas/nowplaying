use std::time::Duration;

use crate::watch::Sink;
use crate::{Artwork, Command, Error, Repeat, Result, Status};

pub(crate) struct Client;

impl Client {
    pub fn new() -> Result<Self> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn players(&self) -> Result<Vec<Player>> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn current(&self) -> Result<Option<Player>> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn watch(&self, _: Sink<()>) -> Result<Watch> {
        Err(Error::UnsupportedPlatform)
    }
}

pub(crate) struct Watch;

pub(crate) struct Player;

impl Player {
    pub fn id(&self) -> &str {
        ""
    }

    pub fn app(&self) -> &str {
        ""
    }

    /// No player exists here, so this only keeps `==` reflexive.
    pub fn same(&self, _: &Self) -> bool {
        true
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

    pub fn set_shuffle(&self, _: bool) -> Result<()> {
        Err(Error::UnsupportedPlatform)
    }

    pub fn set_repeat(&self, _: Repeat) -> Result<()> {
        Err(Error::UnsupportedPlatform)
    }
}
