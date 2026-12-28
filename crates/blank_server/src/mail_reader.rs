//! Reading one thread as one person's own mailbox has it. The worker hands this part the
//! whole thread; it answers what became of the reading.

use std::sync::Arc;

use crate::shared::Shared;

/// One reading handed to the reader: the reading's id, the person whose mailbox is read,
/// their thread's id, the fingerprints of the thread's emails, and an address to add when
/// the button asked for one.
pub(crate) struct ReadingWork {
    pub id: i64,
    pub person: String,
    pub thread_id: i64,
    pub fingerprints: Vec<String>,
    pub add: Option<String>,
}

/// How a reading ended. The worker handles every end; the reader fills them in.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadingEnd {
    /// A row was suggested, with this id.
    Suggested(i64),
    /// The thread was read and no change was needed.
    Nothing,
    /// No AI is ready now; try again later.
    Later,
    /// The reading could not be made.
    Failed,
}

/// Reads one thread for the AI.
pub(crate) async fn read(shared: &Arc<Shared>, work: ReadingWork) -> ReadingEnd {
    let ReadingWork {
        id,
        person,
        thread_id,
        fingerprints,
        add,
    } = work;
    let _ = (id, person, thread_id, fingerprints, add, shared);
    ReadingEnd::Later
}
