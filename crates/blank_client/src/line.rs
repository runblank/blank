//! A line to a Blank machine: opens over TLS, shows a pass, renews it and comes back.

use std::{
    future::Future,
    pin::Pin,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::Context as _;
use blank_protocol::{Method, Nothing};
use rand::RngExt;
use serde_json::{Value, json};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Error as WsError, http::StatusCode},
};

use crate::connection::{self, KeepAlive, Notices, TalkEnd, status_of};

/// One place to open a line to, with the pass it shows. It has no `Debug`, so that the
/// pass is never printed by accident.
#[derive(Clone)]
pub struct Place {
    /// The machine's address: `https://<host>`, or `http://127.0.0.1:<port>` for a stand-in.
    pub address: String,
    /// The host's cookie for that address, when it has one.
    pub cookie: Option<String>,
    /// The pass the machine checks.
    pub pass: String,
    /// When the pass ends, in seconds since 1970.
    pub ends: u64,
}

/// Why a line ends and does not come back by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The person must sign in again.
    SignInAgain,
    /// There is no workspace for this account.
    NoWorkspace,
    /// The subscription is over.
    Closed,
    /// The machine does not let this account in.
    NotLetIn,
    /// The machine speaks another version of the protocol.
    OtherVersion,
}

/// What asking for the next place and pass answers.
pub enum PassAnswer {
    /// A place to open a line to, with its pass.
    Place(Place),
    /// The service cannot be reached now.
    Unreachable,
    /// The machine is still starting; ask again after that many seconds.
    Starting { seconds: u64 },
    /// Waiting does not heal this reason.
    Stop(Reason),
}

/// Something a line can ask, any number of times, for the next place and pass.
pub trait Passes: Send + 'static {
    /// Asks for the next place and pass.
    fn next(&mut self) -> Pin<Box<dyn Future<Output = PassAnswer> + Send + '_>>;
}

impl<T: Passes + ?Sized> Passes for Box<T> {
    fn next(&mut self) -> Pin<Box<dyn Future<Output = PassAnswer> + Send + '_>> {
        (**self).next()
    }
}

/// The call that renews the pass an open line shows. It is declared here until the
/// protocol crate names it.
pub struct Renew;

impl Method for Renew {
    const NAME: &'static str = "renew";
    type Params = Value;
    type Answer = Nothing;
}

/// How long the line waits between tries and how it looks after an open line. The normal
/// values are the ones a line uses; a check may set smaller ones.
#[derive(Clone, Debug)]
pub struct Waits {
    /// How long to wait after failed tries, in order; the last one repeats.
    pub backoff: [Duration; 6],
    /// How much of a wait chance may add or take, as a fraction such as `0.2`.
    pub spread: f64,
    /// How long a line must stay open before waits begin at the first one again.
    pub open_reset: Duration,
    /// How long without hearing anything before the line sends a ping.
    pub ping_after: Duration,
    /// How long without hearing anything before the line is lost.
    pub dead_after: Duration,
    /// How often the line looks at the wall clock while open.
    pub look_every: Duration,
    /// How long before a pass ends the line renews it.
    pub renew_before: Duration,
    /// A pass shorter than this is renewed halfway through.
    pub short_pass: Duration,
    /// How long to wait before trying to renew again after a failure.
    pub renew_retry: Duration,
    /// How long connecting may take.
    pub connect: Duration,
}

impl Default for Waits {
    fn default() -> Waits {
        Waits {
            backoff: [
                Duration::from_secs(1),
                Duration::from_secs(2),
                Duration::from_secs(4),
                Duration::from_secs(8),
                Duration::from_secs(15),
                Duration::from_secs(30),
            ],
            spread: 0.2,
            open_reset: Duration::from_secs(60),
            ping_after: Duration::from_secs(25),
            dead_after: Duration::from_secs(60),
            look_every: Duration::from_secs(1),
            renew_before: Duration::from_secs(5 * 60),
            short_pass: Duration::from_secs(10 * 60),
            renew_retry: Duration::from_secs(30),
            connect: Duration::from_secs(10),
        }
    }
}

impl Waits {
    /// How long to wait after `failed` tries in a row, with chance's spread.
    fn backoff_wait(&self, failed: usize) -> Duration {
        let index = failed.min(self.backoff.len() - 1);
        self.jittered(self.backoff[index], rand::rng().random::<f64>())
    }

    /// `base` made shorter or longer by `spread`, with `roll` between 0 and 1.
    fn jittered(&self, base: Duration, roll: f64) -> Duration {
        let factor = 1.0 - self.spread + roll * 2.0 * self.spread;
        base.mul_f64(factor.max(0.0))
    }

    /// When to renew a pass that ends at `ends`, seen at `now`.
    fn renew_at(&self, ends: u64, now: SystemTime) -> SystemTime {
        let end = UNIX_EPOCH + Duration::from_secs(ends);
        let remaining = end.duration_since(now).unwrap_or(Duration::ZERO);
        if remaining < self.short_pass {
            now + remaining / 2
        } else {
            end.checked_sub(self.renew_before).unwrap_or(now)
        }
    }
}

/// What a line tells the app, in order.
pub enum Update {
    /// The line is trying to connect, for the first time or again. `since` is when it has
    /// been without a line.
    Trying { since: Instant },
    /// The line is open: its new connection and what the machine says unasked.
    Open {
        connection: connection::Connection,
        notices: Notices,
    },
    /// The open line ended once.
    Lost,
    /// The line ended for a reason that waiting does not heal.
    Over(Reason),
}

/// What the app hears from a line. It ends when the line is over or dropped.
pub type Updates = mpsc::UnboundedReceiver<Update>;

/// A line to a machine that opens, renews its pass and comes back by itself. Dropping it
/// closes its socket and ends its thread.
pub struct Line {
    tries: mpsc::UnboundedSender<()>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Line {
    /// Starts a line with what gives its passes and how long it waits. The line starts
    /// trying at once and tells the app through the returned [`Updates`].
    pub fn start<P: Passes>(passes: P, waits: Waits) -> anyhow::Result<(Line, Updates)> {
        let (tries, trying) = mpsc::unbounded_channel();
        let (stop, stopped) = oneshot::channel();
        let (updates, heard) = mpsc::unbounded_channel();
        let thread = std::thread::Builder::new()
            .name("blank-line".to_string())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        tracing::error!(%error, "the line's runtime could not start");
                        return;
                    }
                };
                runtime.block_on(run(passes, waits, updates, trying, stopped));
            })
            .context("start the line's thread")?;
        Ok((
            Line {
                tries,
                stop: Some(stop),
                thread: Some(thread),
            },
            heard,
        ))
    }

    /// Makes the line try at once instead of waiting before its next try.
    pub fn try_now(&self) {
        let _ = self.tries.send(());
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// How an open line ended.
enum Left {
    /// The line was dropped.
    Stop,
    /// The socket ended or the pass ended; `fresh` says the next try needs a new pass.
    Lost { fresh: bool },
    /// The pass is for another address; the line moves there at once.
    Moved(Place),
    /// Waiting does not heal why the line ended.
    Ended(Reason),
}

/// Why a connect attempt did not open.
enum Failed {
    /// The machine refused the pass; the next try asks for a new one.
    Fresh,
    /// The machine could not be reached now.
    Unreachable,
    /// Waiting does not heal this.
    Over(Reason),
}

/// Runs one line until it is dropped or over.
async fn run<P: Passes>(
    mut passes: P,
    waits: Waits,
    updates: mpsc::UnboundedSender<Update>,
    mut tries: mpsc::UnboundedReceiver<()>,
    mut stop: oneshot::Receiver<()>,
) {
    let start = Instant::now();
    if updates.send(Update::Trying { since: start }).is_err() {
        return;
    }
    let mut failed = 0usize;
    let mut current: Option<(Place, SystemTime)> = None;
    let mut pending: Option<Place> = None;
    loop {
        let (mut place, mut got) = match pending.take() {
            Some(place) => {
                let now = SystemTime::now();
                current = Some((place.clone(), now));
                (place, now)
            }
            None => match current.clone() {
                Some(held) => held,
                None => {
                    let answer = tokio::select! {
                        _ = &mut stop => return,
                        answer = passes.next() => answer,
                    };
                    match answer {
                        PassAnswer::Place(place) => {
                            let now = SystemTime::now();
                            current = Some((place.clone(), now));
                            (place, now)
                        }
                        PassAnswer::Unreachable => {
                            if !wait_backoff(&waits, &mut failed, &mut tries, &mut stop).await {
                                return;
                            }
                            continue;
                        }
                        PassAnswer::Starting { seconds } => {
                            if !wait_for(Duration::from_secs(seconds), &mut tries, &mut stop).await
                            {
                                return;
                            }
                            continue;
                        }
                        PassAnswer::Stop(reason) => {
                            let _ = updates.send(Update::Over(reason));
                            return;
                        }
                    }
                }
            },
        };

        // An address or pass that cannot be written is refused without a network try.
        let built = connection::websocket_address(&place.address).and_then(|address| {
            connection::request(&address, &place.pass, place.cookie.as_deref()).ok()
        });
        let Some(request) = built else {
            current = None;
            if !wait_backoff(&waits, &mut failed, &mut tries, &mut stop).await {
                return;
            }
            continue;
        };

        let attempt = tokio::select! {
            _ = &mut stop => return,
            attempt = tokio::time::timeout(
                waits.connect,
                connect_async_with_config(request, Some(connection::socket_config()), false),
            ) => attempt,
        };
        let socket = match attempt {
            Ok(Ok((socket, _))) => socket,
            Ok(Err(error)) => match connect_failure(&error) {
                Failed::Fresh => {
                    current = None;
                    if !wait_backoff(&waits, &mut failed, &mut tries, &mut stop).await {
                        return;
                    }
                    continue;
                }
                Failed::Unreachable => {
                    if !wait_backoff(&waits, &mut failed, &mut tries, &mut stop).await {
                        return;
                    }
                    continue;
                }
                Failed::Over(reason) => {
                    let _ = updates.send(Update::Over(reason));
                    return;
                }
            },
            Err(_) => {
                if !wait_backoff(&waits, &mut failed, &mut tries, &mut stop).await {
                    return;
                }
                continue;
            }
        };

        let pipe = connection::pipe();
        let (close, closed) = oneshot::channel();
        let keep = KeepAlive {
            ping_after: waits.ping_after,
            dead_after: waits.dead_after,
            look_every: waits.look_every,
        };
        let mut talker = tokio::spawn(connection::talk(
            socket,
            pipe.asked,
            pipe.tell,
            Some(closed),
            Some(keep),
        ));
        let connection = pipe.connection;
        if updates
            .send(Update::Open {
                connection: connection.clone(),
                notices: pipe.notices,
            })
            .is_err()
        {
            drop(close);
            return;
        }
        let mut close = Some(close);
        let opened = Instant::now();
        current = Some((place.clone(), got));
        let mut end_at = UNIX_EPOCH + Duration::from_secs(place.ends);
        let mut next_renew = waits.renew_at(place.ends, got);
        let left = loop {
            let now = SystemTime::now();
            if now >= end_at {
                close_talk(close.take(), talker).await;
                break Left::Lost { fresh: true };
            }
            if now >= next_renew {
                let attempt = SystemTime::now();
                let answer = tokio::select! {
                    _ = &mut stop => break Left::Stop,
                    done = &mut talker => break Left::Lost {
                        fresh: matches!(done, Ok(TalkEnd::PassEnded)) || SystemTime::now() >= end_at,
                    },
                    answer = tokio::time::timeout(
                        end_at.duration_since(now).unwrap_or(Duration::ZERO),
                        passes.next(),
                    ) => answer,
                };
                let answer = match answer {
                    Ok(answer) => answer,
                    Err(_) => {
                        close_talk(close.take(), talker).await;
                        break Left::Lost { fresh: true };
                    }
                };
                match answer {
                    PassAnswer::Place(new) => {
                        if new.address.trim_end_matches('/') != place.address.trim_end_matches('/')
                        {
                            if connection::websocket_address(&new.address).is_none() {
                                next_renew = attempt + waits.renew_retry;
                                continue;
                            }
                            close_talk(close.take(), talker).await;
                            break Left::Moved(new);
                        }
                        let params = json!({"pass": &new.pass});
                        let answered = tokio::select! {
                            _ = &mut stop => break Left::Stop,
                            done = &mut talker => break Left::Lost {
                                fresh: matches!(done, Ok(TalkEnd::PassEnded)) || SystemTime::now() >= end_at,
                            },
                            answered = tokio::time::timeout(
                                waits.renew_retry,
                                connection.call::<Renew>(params),
                            ) => answered,
                        };
                        match answered {
                            Ok(Ok(_)) => {
                                place = new;
                                got = SystemTime::now();
                                current = Some((place.clone(), got));
                                end_at = UNIX_EPOCH + Duration::from_secs(place.ends);
                                next_renew = waits.renew_at(place.ends, got);
                            }
                            _ => {
                                next_renew = attempt + waits.renew_retry;
                            }
                        }
                    }
                    PassAnswer::Stop(reason) => {
                        close_talk(close.take(), talker).await;
                        break Left::Ended(reason);
                    }
                    PassAnswer::Unreachable | PassAnswer::Starting { .. } => {
                        next_renew = attempt + waits.renew_retry;
                    }
                }
                continue;
            }
            let until_end = end_at.duration_since(now).unwrap_or(Duration::ZERO);
            let until_renew = next_renew.duration_since(now).unwrap_or(Duration::ZERO);
            let look = waits
                .look_every
                .min(until_end)
                .min(until_renew)
                .max(Duration::from_millis(1));
            tokio::select! {
                _ = &mut stop => break Left::Stop,
                done = &mut talker => break Left::Lost {
                    fresh: matches!(done, Ok(TalkEnd::PassEnded)) || SystemTime::now() >= end_at,
                },
                _ = tries.recv() => continue,
                _ = tokio::time::sleep(look) => continue,
            }
        };
        match left {
            Left::Stop => return,
            Left::Lost { fresh } => {
                if opened.elapsed() >= waits.open_reset {
                    failed = 0;
                }
                if fresh {
                    current = None;
                }
                let _ = updates.send(Update::Lost);
                let _ = updates.send(Update::Trying {
                    since: Instant::now(),
                });
                if !wait_backoff(&waits, &mut failed, &mut tries, &mut stop).await {
                    return;
                }
            }
            Left::Moved(new) => {
                if opened.elapsed() >= waits.open_reset {
                    failed = 0;
                }
                let _ = updates.send(Update::Lost);
                let _ = updates.send(Update::Trying {
                    since: Instant::now(),
                });
                pending = Some(new);
            }
            Left::Ended(reason) => {
                if updates.send(Update::Lost).is_err() {
                    return;
                }
                let _ = updates.send(Update::Over(reason));
                return;
            }
        }
    }
}

/// Asks the open line to close and waits a moment for it.
async fn close_talk(close: Option<oneshot::Sender<()>>, mut talker: JoinHandle<TalkEnd>) {
    drop(close);
    if tokio::time::timeout(Duration::from_millis(500), &mut talker)
        .await
        .is_err()
    {
        talker.abort();
    }
}

/// Waits before the next try, unless the line is dropped or the app asks for a try now.
async fn wait_backoff(
    waits: &Waits,
    failed: &mut usize,
    tries: &mut mpsc::UnboundedReceiver<()>,
    stop: &mut oneshot::Receiver<()>,
) -> bool {
    let delay = waits.backoff_wait(*failed);
    *failed += 1;
    wait_for(delay, tries, stop).await
}

/// Waits for `delay`, unless the line is dropped or the app asks for a try now.
async fn wait_for(
    delay: Duration,
    tries: &mut mpsc::UnboundedReceiver<()>,
    stop: &mut oneshot::Receiver<()>,
) -> bool {
    tokio::select! {
        _ = &mut *stop => false,
        _ = tries.recv() => true,
        _ = tokio::time::sleep(delay) => true,
    }
}

/// Why a connect attempt failed, from the HTTP answer when there was one.
fn connect_failure(error: &WsError) -> Failed {
    match status_of(error) {
        Some(StatusCode::UNAUTHORIZED) => Failed::Fresh,
        Some(StatusCode::FORBIDDEN) => Failed::Over(Reason::NotLetIn),
        Some(StatusCode::UPGRADE_REQUIRED) => Failed::Over(Reason::OtherVersion),
        _ => Failed::Unreachable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_grow_and_spread() {
        let waits = Waits::default();
        let seconds = [1, 2, 4, 8, 15, 30];
        for failed in 0..8 {
            let base = Duration::from_secs(seconds[failed.min(seconds.len() - 1)]);
            let wait = waits.backoff_wait(failed);
            assert!(wait >= base.mul_f64(0.8));
            assert!(wait <= base.mul_f64(1.2));
        }
        let base = Duration::from_secs(4);
        assert_eq!(waits.jittered(base, 0.0), Duration::from_millis(3200));
        assert_eq!(waits.jittered(base, 0.5), base);
        assert_eq!(waits.jittered(base, 1.0), Duration::from_millis(4800));
    }

    #[test]
    fn a_short_pass_renews_halfway() {
        let waits = Waits::default();
        let now = UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert_eq!(
            waits.renew_at(1_000_000 + 3600, now),
            now + Duration::from_secs(3300)
        );
        assert_eq!(
            waits.renew_at(1_000_000 + 400, now),
            now + Duration::from_secs(200)
        );
        assert_eq!(waits.renew_at(1_000_000, now), now);
    }
}
