//! Messages that wait for their turn to go out. Meta takes only so many a second from one
//! number, and to the same person one every 6 seconds, of which some may come early. What
//! waits stands in the table of messages as `sending` until Meta took it, so a restart
//! loses nothing.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use blank_db::{WhatsAppBy, WhatsAppNumber};
use tokio::sync::Notify;

use crate::shared::Shared;

/// The time between two messages of a number that is also on a phone: 20 a second.
const ON_PHONE_APART: Duration = Duration::from_millis(50);

/// The time between two messages of a number that is only in Blank: 80 a second.
const ONLY_HERE_APART: Duration = Duration::from_micros(12_500);

/// The time between two messages of a number that Meta made fast: 1,000 a second.
const FAST_APART: Duration = Duration::from_millis(1);

/// How many messages of one number are on their way to Meta before the next one of many goes.
/// So there is always room for what somebody writes in a chat.
const MOST_ON_THEIR_WAY: usize = 64;

/// The time between two messages to the same person, in the long run.
const PERSON_APART: Duration = Duration::from_secs(6);

/// How far ahead of that somebody may write, which is ten messages in a row. Meta allows 45.
const AHEAD: Duration = Duration::from_secs(6 * 9);

/// How long a message on its way to Meta gets before its number stands still, and how often
/// Blank looks whether it arrived.
const ARRIVES_IN: Duration = Duration::from_secs(10);
const LOOKS_EVERY: Duration = Duration::from_millis(50);

/// The most messages that are handed over again at once.
const MOST_WAITING: u32 = 100_000;

/// One message that waits for its turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Waiting {
    pub(super) message: String,
    pub(super) chat: String,
    /// It is one of many, as in a campaign. What somebody wrote in a chat goes first.
    pub(super) one_of_many: bool,
}

/// What became of a message when it was its turn.
pub(super) enum Went {
    /// Meta took it or said no, and that is kept.
    Over,
    /// Meta wants fewer messages: this one goes again after a while, and so does
    /// everything else of the number when it isn't only about this person.
    Later { after: Duration, whole_number: bool },
}

/// The messages that wait, for every number.
#[derive(Default)]
pub(crate) struct Outbox {
    numbers: Mutex<HashMap<String, Arc<OfNumber>>>,
}

/// The messages of one number.
struct OfNumber {
    queue: Mutex<Queue>,
    /// Wakes whoever sends them when something came or was finished.
    moved: Notify,
}

struct Queue {
    first: VecDeque<Waiting>,
    many: VecDeque<Waiting>,
    /// Every message that waits or is on its way, so that none goes out twice.
    known: HashSet<String>,
    /// The time between two messages.
    apart: Duration,
    /// From when the next one may go.
    from: Instant,
    /// Until when the messages to a chat are spread out, one every 6 seconds.
    chats: HashMap<String, Instant>,
    /// The chats with a message on its way, whose next one waits for it.
    on_its_way: HashSet<String>,
    /// Somebody is sending what waits here.
    worked: bool,
    /// Nothing may go, because the number can't send for a while.
    held: bool,
}

/// What can be done now.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Go(Waiting),
    /// Nothing before this moment, or before a message on its way is over.
    Wait(Option<Instant>),
    Nothing,
}

impl Queue {
    fn new(now: Instant) -> Queue {
        Queue {
            first: VecDeque::new(),
            many: VecDeque::new(),
            known: HashSet::new(),
            apart: ON_PHONE_APART,
            from: now,
            chats: HashMap::new(),
            on_its_way: HashSet::new(),
            worked: false,
            held: false,
        }
    }

    /// Puts a message at the end, unless it is here already.
    fn add(&mut self, waiting: Waiting) {
        if self.known.insert(waiting.message.clone()) {
            match waiting.one_of_many {
                true => self.many.push_back(waiting),
                false => self.first.push_back(waiting),
            }
        }
    }

    /// Takes the next message that may go now.
    fn next(&mut self, now: Instant) -> Next {
        if self.first.is_empty() && self.many.is_empty() {
            // One on its way may have to go again.
            return match self.on_its_way.is_empty() {
                true => Next::Nothing,
                false => Next::Wait(None),
            };
        }
        if self.held {
            return Next::Wait(None);
        }
        if now < self.from {
            return Next::Wait(Some(self.from));
        }
        self.chats.retain(|_, until| *until > now);
        let room = self.on_its_way.len() < MOST_ON_THEIR_WAY;
        let many = room.then_some(&mut self.many);
        for lane in std::iter::once(&mut self.first).chain(many) {
            let free = lane.iter().position(|waiting| {
                let until = self.chats.get(&waiting.chat);
                !self.on_its_way.contains(&waiting.chat)
                    && until.is_none_or(|until| *until <= now + AHEAD)
            });
            if let Some(waiting) = free.and_then(|place| lane.remove(place)) {
                self.from = now + self.apart;
                let until = self.chats.entry(waiting.chat.clone()).or_insert(now);
                *until += PERSON_APART;
                self.on_its_way.insert(waiting.chat.clone());
                return Next::Go(waiting);
            }
        }
        // A chat with a message on its way is looked at again when that one is over.
        let many = self.many.iter().filter(|_| room);
        let soonest = self.first.iter().chain(many).filter_map(|waiting| {
            let until = self.chats.get(&waiting.chat)?;
            let free = !self.on_its_way.contains(&waiting.chat);
            free.then(|| until.checked_sub(AHEAD)).flatten()
        });
        Next::Wait(soonest.min())
    }

    /// A message that was on its way is over, or has to go again.
    fn over(&mut self, waiting: Waiting, went: Went, now: Instant) {
        self.on_its_way.remove(&waiting.chat);
        let Went::Later {
            after,
            whole_number,
        } = went
        else {
            self.known.remove(&waiting.message);
            return;
        };
        if whole_number {
            self.from = self.from.max(now + after);
        }
        self.chats.insert(waiting.chat.clone(), now + after + AHEAD);
        match waiting.one_of_many {
            true => self.many.push_front(waiting),
            false => self.first.push_front(waiting),
        }
    }
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The messages of one number, which stand still until this is dropped.
pub(super) struct Held(Arc<OfNumber>);

impl Drop for Held {
    fn drop(&mut self) {
        lock(&self.0.queue).held = false;
        self.0.moved.notify_one();
    }
}

/// Lets nothing of this number out from now on, and gives what is on its way the time to
/// arrive.
pub(super) async fn hold(shared: &Shared, number: &str) -> Held {
    let held = Held(of_number(shared, number));
    lock(&held.0.queue).held = true;
    let begun = Instant::now();
    while begun.elapsed() < ARRIVES_IN && !lock(&held.0.queue).on_its_way.is_empty() {
        tokio::time::sleep(LOOKS_EVERY).await;
    }
    held
}

fn of_number(shared: &Shared, number: &str) -> Arc<OfNumber> {
    lock(&shared.whatsapp.outbox.numbers)
        .entry(number.to_string())
        .or_insert_with(|| {
            Arc::new(OfNumber {
                queue: Mutex::new(Queue::new(Instant::now())),
                moved: Notify::new(),
            })
        })
        .clone()
}

/// Hands over messages that stand in the table as `sending`. They go out in this order,
/// each as soon as Meta allows it.
pub(super) fn hand_over(
    shared: &Arc<Shared>,
    number: &WhatsAppNumber,
    messages: impl IntoIterator<Item = Waiting>,
) {
    let of_number = of_number(shared, &number.name);
    let begin = {
        let mut queue = lock(&of_number.queue);
        queue.apart = match (number.on_phone, number.fast) {
            (true, _) => ON_PHONE_APART,
            (false, false) => ONLY_HERE_APART,
            (false, true) => FAST_APART,
        };
        for waiting in messages {
            queue.add(waiting);
        }
        !std::mem::replace(&mut queue.worked, true)
    };
    if begin {
        tokio::spawn(work(shared.clone(), of_number));
    } else {
        of_number.moved.notify_one();
    }
}

/// Forgets what waits. It still stands in the table, and is handed over again from there.
pub(crate) fn empty(shared: &Shared) {
    for of_number in lock(&shared.whatsapp.outbox.numbers).values() {
        let mut queue = lock(&of_number.queue);
        let queue = &mut *queue;
        for waiting in queue.first.drain(..).chain(queue.many.drain(..)) {
            queue.known.remove(&waiting.message);
        }
    }
}

/// Waits until the workspace is open, and then hands over what still waits from before.
pub(crate) async fn start_on_open(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    while shared.database().is_none() {
        if watch.changed().await.is_err() {
            return;
        }
    }
    refill(&shared).await;
}

/// Hands over again every message that stands in the table as `sending`, once the workspace
/// is open.
pub(crate) async fn refill(shared: &Arc<Shared>) {
    let Some(db) = shared.database() else {
        return;
    };
    let numbers = db.whatsapp_numbers(WhatsAppBy::Blank).await;
    let (numbers, waiting) = match (numbers, db.whatsapp_sending(MOST_WAITING).await) {
        (Ok(numbers), Ok(waiting)) => (numbers, waiting),
        (Err(error), _) | (_, Err(error)) => {
            tracing::warn!(reason = %format!("{error:#}"), "no WhatsApp message goes out");
            return;
        }
    };
    for number in numbers {
        let own = waiting
            .iter()
            .filter(|message| message.number == number.name);
        let own = own.map(|message| Waiting {
            message: message.id.clone(),
            chat: message.chat.clone(),
            one_of_many: message.campaign.is_some(),
        });
        hand_over(shared, &number, own);
    }
}

/// Sends what waits for one number until nothing does.
async fn work(shared: Arc<Shared>, of_number: Arc<OfNumber>) {
    loop {
        let next = {
            let mut queue = lock(&of_number.queue);
            let next = queue.next(Instant::now());
            queue.worked = next != Next::Nothing;
            next
        };
        match next {
            Next::Go(waiting) => {
                let (shared, of_number) = (shared.clone(), of_number.clone());
                tokio::spawn(async move {
                    let went = super::send::send(&shared, &waiting.message).await;
                    lock(&of_number.queue).over(waiting, went, Instant::now());
                    of_number.moved.notify_one();
                });
            }
            Next::Wait(Some(from)) => {
                tokio::select! {
                    () = tokio::time::sleep_until(from.into()) => {}
                    () = of_number.moved.notified() => {}
                }
            }
            Next::Wait(None) => of_number.moved.notified().await,
            Next::Nothing => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(message: &str, chat: &str, one_of_many: bool) -> Waiting {
        Waiting {
            message: message.to_string(),
            chat: chat.to_string(),
            one_of_many,
        }
    }

    fn gone(next: Next) -> String {
        match next {
            Next::Go(waiting) => waiting.message,
            other => panic!("nothing may go: {other:?}"),
        }
    }

    #[test]
    fn each_waits_for_its_number_and_its_person() {
        let start = Instant::now();
        let mut queue = Queue::new(start);
        queue.add(message("m_1", "c_1", true));
        queue.add(message("m_2", "c_2", false));
        queue.add(message("m_3", "c_2", false));

        // What somebody wrote goes before a campaign, and 50 milliseconds lie between two.
        assert_eq!(gone(queue.next(start)), "m_2");
        let second = start + ON_PHONE_APART;
        assert_eq!(queue.next(start), Next::Wait(Some(second)));
        assert_eq!(gone(queue.next(second)), "m_1");

        // The next message of a chat waits for the one on its way.
        let third = second + ON_PHONE_APART;
        assert_eq!(queue.next(third), Next::Wait(None));
        queue.over(message("m_2", "c_2", false), Went::Over, third);
        assert_eq!(gone(queue.next(third)), "m_3");
    }

    #[test]
    fn the_same_person_gets_ten_in_a_row_and_then_one_every_six_seconds() {
        let start = Instant::now();
        let mut queue = Queue::new(start);
        queue.apart = Duration::ZERO;
        for at in 0..11 {
            queue.add(message(&format!("m_{at}"), "c_1", false));
        }
        for at in 0..10 {
            let sent = gone(queue.next(start));
            assert_eq!(sent, format!("m_{at}"));
            queue.over(message(&sent, "c_1", false), Went::Over, start);
        }
        let eleventh = start + PERSON_APART;
        assert_eq!(queue.next(start), Next::Wait(Some(eleventh)));
        assert_eq!(gone(queue.next(eleventh)), "m_10");
        queue.over(message("m_10", "c_1", false), Went::Over, eleventh);
        assert_eq!(queue.next(eleventh), Next::Nothing);
    }

    #[test]
    fn a_message_that_is_handed_over_twice_goes_once() {
        let start = Instant::now();
        let mut queue = Queue::new(start);
        queue.add(message("m_1", "c_1", false));
        queue.add(message("m_1", "c_1", false));
        assert_eq!(gone(queue.next(start)), "m_1");
        queue.add(message("m_1", "c_1", false));
        queue.over(message("m_1", "c_1", false), Went::Over, start);
        assert_eq!(queue.next(start), Next::Nothing);
    }

    #[test]
    fn what_meta_takes_later_goes_again_in_its_place() {
        let start = Instant::now();
        let mut queue = Queue::new(start);
        queue.add(message("m_1", "c_1", false));
        queue.add(message("m_2", "c_1", false));
        queue.add(message("m_3", "c_2", false));
        assert_eq!(gone(queue.next(start)), "m_1");
        let (after, whole_number) = (Duration::from_secs(30), true);
        let later = Went::Later {
            after,
            whole_number,
        };
        queue.over(message("m_1", "c_1", false), later, start);
        let soon = start + PERSON_APART;
        assert_eq!(queue.next(soon), Next::Wait(Some(start + after)));
        assert_eq!(gone(queue.next(start + after)), "m_1");
    }
}
