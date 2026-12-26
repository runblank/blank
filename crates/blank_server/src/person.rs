//! One person's own part of what the server holds: their notices and the windows they
//! have open.
use crate::tried::TriedChanges;
use blank_protocol::{LookAt, LookContent, LookSize, Notice, PictureAnswer, PictureAsked};
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::{broadcast, oneshot};
/// How many notices a connection may fall behind before it is told to read everything
/// again.
const NOTICE_ROOM: usize = 64;
/// How long the server waits for a window to draw a picture.
const PICTURE_WAIT: Duration = Duration::from_secs(15);
/// What a picture request says when no window of this person is open.
const NO_WINDOW: &str = "No window of Blank is open, so there is no picture.";
/// One person's part of the server.
pub(crate) struct Person {
    /// What is said to this person's windows.
    notices: broadcast::Sender<Notice>,
    /// The pictures the server waits for one of their windows to draw, by request id.
    pictures: Mutex<HashMap<u64, oneshot::Sender<PictureAnswer>>>,
    /// The number the next picture request gets. It counts up from 1.
    next_picture: AtomicU64,
    /// The changes that passed their trial, kept for a short time.
    tried: TriedChanges,
}
impl Person {
    /// An empty part with its own notices.
    pub(crate) fn new() -> Person {
        let (notices, _) = broadcast::channel(NOTICE_ROOM);
        Person {
            notices,
            pictures: Mutex::new(HashMap::new()),
            next_picture: AtomicU64::new(1),
            tried: TriedChanges::new(),
        }
    }
    /// The changes that passed their trial, kept for a short time.
    pub(crate) fn tried(&self) -> &TriedChanges {
        &self.tried
    }
    /// Says something to this person's windows. With none open, nobody hears it.
    pub(crate) fn tell(&self, notice: Notice) {
        let _ = self.notices.send(notice);
    }
    /// What the server says to this person's windows from now on.
    pub(crate) fn notices(&self) -> broadcast::Receiver<Notice> {
        self.notices.subscribe()
    }
    /// Asks a window to draw a picture, and waits at most fifteen seconds for its answer.
    pub(crate) async fn ask_picture(
        &self,
        screen: LookAt,
        content: LookContent,
        size: Option<LookSize>,
    ) -> Result<PictureAnswer, String> {
        let id = self.next_picture.fetch_add(1, Ordering::Relaxed);
        let (waiting, answer) = oneshot::channel();
        self.pictures.lock().unwrap().insert(id, waiting);
        let asked = PictureAsked {
            id,
            screen,
            content,
            size,
        };
        if self.notices.send(Notice::Picture(Box::new(asked))).is_err() {
            self.pictures.lock().unwrap().remove(&id);
            return Err(NO_WINDOW.to_string());
        }
        match tokio::time::timeout(PICTURE_WAIT, answer).await {
            Ok(Ok(answer)) => Ok(answer),
            _ => {
                self.pictures.lock().unwrap().remove(&id);
                Err("No window of Blank answered in time, so there is no picture.".to_string())
            }
        }
    }
    /// Takes a window's answer to a picture the server asked for. An answer to a request
    /// that already gave up is dropped.
    pub(crate) fn picture_answer(&self, answer: PictureAnswer) {
        let waiting = self.pictures.lock().unwrap().remove(&answer.id);
        if let Some(waiting) = waiting {
            let _ = waiting.send(answer);
        }
    }
}
