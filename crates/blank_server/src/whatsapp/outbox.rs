//! Messages that wait for their turn to go out. Meta takes only so many a second from one
//! number, and to the same person one every 6 seconds, of which some may come early. What
//! waits stands in the table of messages as `sending` until Meta took it, so a restart
//! loses nothing.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

/// The time between two messages of a number that is also on a phone: 20 a second.
const ON_PHONE_APART: Duration = Duration::from_millis(50);

/// The time between two messages of a number that is only in Blank: 80 a second.
const ONLY_HERE_APART: Duration = Duration::from_micros(12_500);

/// The time between two messages to the same person, in the long run.
const PERSON_APART: Duration = Duration::from_secs(6);

/// How far ahead of that somebody may write, which is ten messages in a row. Meta allows 45.
const AHEAD: Duration = Duration::from_secs(6 * 9);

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
        if now < self.from {
            return Next::Wait(Some(self.from));
        }
        self.chats.retain(|_, until| *until > now);
        for lane in [&mut self.first, &mut self.many] {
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
        let soonest = self.first.iter().chain(&self.many).filter_map(|waiting| {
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
