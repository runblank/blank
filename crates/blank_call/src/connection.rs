//! The connection with Meta that carries the voices of one call.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
};

use crate::{incoming::Packet, line::Came, link::Link};

/// What the connection tells.
pub enum Told {
    /// What this computer says of its sound, for Meta.
    Ours(String),
    /// Voices can go both ways.
    Connected,
    /// A piece of their voice.
    Heard(Packet),
    /// There is no connection, or not any more.
    Lost,
}

/// What the connection is asked to do.
pub enum Asked {
    /// Take a packet that came in.
    Take(Came),
    /// Send a piece of this person's voice, and when it is heard, as in [`Packet`].
    Say(Vec<u8>, u32),
    /// Connect with Meta, which answered the offer of this computer.
    Answered(String),
    Close,
}

/// A connection that is open. Dropping it closes it.
pub struct Connection {
    asks: Sender<Asked>,
    over: Arc<AtomicBool>,
}

impl Connection {
    /// Connects with Meta after `offer`, its words about the sound of a call, or begins one
    /// with an offer of this computer. Returns at once and tells the rest to `told`.
    pub fn open(offer: Option<String>, told: impl FnMut(Told) + Send + 'static) -> Self {
        let (asks, asked) = mpsc::channel();
        let over = Arc::new(AtomicBool::new(false));
        let mut told = Box::new(told);
        let connection = Self {
            asks: asks.clone(),
            over: over.clone(),
        };
        let run = move || match Link::new(offer, asks, over.clone(), &mut *told) {
            Ok(mut link) => link.run(&asked, &mut *told),
            Err(error) => {
                tracing::warn!(%error, "a call could not be prepared");
                told(Told::Lost);
            }
        };
        let thread = thread::Builder::new().name("call".into());
        if let Err(error) = thread.spawn(run) {
            tracing::warn!(%error, "a call could not be started");
        }
        connection
    }

    pub fn say(&self, voice: Vec<u8>, time: u32) {
        self.asks.send(Asked::Say(voice, time)).ok();
    }

    pub fn answered(&self, theirs: String) {
        self.asks.send(Asked::Answered(theirs)).ok();
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        self.asks.send(Asked::Close).ok();
    }
}
