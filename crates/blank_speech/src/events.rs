//! What a listening tells the window, on a queue a GPUI task can await.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

/// What a listening reports, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Newly settled words, and all the words not settled yet. Both carry the spacing
    /// they need at their start, so appending them gives the text so far.
    Words { settled: String, unsettled: String },
    /// Forget all words of this listening; words in another language come next.
    StartOver,
    /// A language pack is being fetched: its English name, bytes done and bytes in all.
    GettingLanguage { name: String, done: u64, total: u64 },
    /// The language to remember for next time, as its code.
    LanguageKnown(String),
    /// Everything said has been written out and the listening ended.
    Finished,
    /// The named language's pack could not be fetched.
    DownloadFailed(String),
    /// Something else went wrong.
    Failed(String),
}

/// Where a listening's [`Event`]s arrive, in order, for a window to await without polling.
pub struct Events {
    queue: Arc<EventQueue>,
}

/// One wait for the next event of a listening.
pub struct Recv<'a> {
    queue: &'a EventQueue,
}

#[allow(dead_code)]
pub(crate) struct EventSender {
    queue: Arc<EventQueue>,
}

struct EventQueue {
    state: Mutex<QueueState>,
}

struct QueueState {
    events: VecDeque<Event>,
    closed: bool,
    waker: Option<Waker>,
}

impl Events {
    #[allow(dead_code)]
    pub(crate) fn pair() -> (EventSender, Events) {
        let queue = Arc::new(EventQueue {
            state: Mutex::new(QueueState {
                events: VecDeque::new(),
                closed: false,
                waker: None,
            }),
        });
        (
            EventSender {
                queue: queue.clone(),
            },
            Events { queue },
        )
    }

    /// Waits for the next event. Gives `None` after the listening ended.
    pub fn recv(&self) -> Recv<'_> {
        Recv { queue: &self.queue }
    }
}

#[allow(dead_code)]
impl EventSender {
    pub(crate) fn send(&self, event: Event) {
        let waker = {
            let mut state = lock(&self.queue.state);
            if state.closed {
                return;
            }
            state.events.push_back(event);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn close(&self) {
        let waker = {
            let mut state = lock(&self.queue.state);
            state.closed = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl Drop for EventSender {
    fn drop(&mut self) {
        self.close();
    }
}

impl Future for Recv<'_> {
    type Output = Option<Event>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let mut state = lock(&this.queue.state);
        if let Some(event) = state.events.pop_front() {
            return Poll::Ready(Some(event));
        }
        if state.closed {
            return Poll::Ready(None);
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
