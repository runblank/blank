//! The manual an AI reads before it works in a workspace. The `guide` tool gives it: where
//! it begins, and one topic at a time.

/// Where the manual begins: what a workspace is, the tools, and how to work.
const START: &str = include_str!("../manual/start.md");

/// What an AI is told when it reads one email thread.
const READER: &str = include_str!("../manual/reader.md");

/// What an AI is told before its first request: who it works for and how to work in Blank.
const BRIEFING: &str = include_str!("../manual/briefing.md");

/// The page about people: the same wherever Blank runs, then what is different there.
const PEOPLE_HERE: &str = concat!(
    include_str!("../manual/people.md"),
    "\n",
    include_str!("../manual/people_here.md")
);
const PEOPLE_CLOUD: &str = concat!(
    include_str!("../manual/people.md"),
    "\n",
    include_str!("../manual/people_cloud.md")
);
/// The page about files: the same wherever Blank runs, then what is different on a machine.
const FILES_HERE: &str = include_str!("../manual/files.md");
const FILES_CLOUD: &str = concat!(
    include_str!("../manual/files.md"),
    "\n",
    include_str!("../manual/files_cloud.md")
);
/// The manual's topics, by name.
const TOPICS: [(&str, &str); 15] = [
    ("lists", include_str!("../manual/lists.md")),
    ("sheets", include_str!("../manual/sheets.md")),
    ("facts", include_str!("../manual/facts.md")),
    ("changes", include_str!("../manual/changes.md")),
    ("rows", include_str!("../manual/rows.md")),
    ("cards", include_str!("../manual/cards.md")),
    ("scheduling", include_str!("../manual/scheduling.md")),
    ("editing", include_str!("../manual/editing.md")),
    ("layout", include_str!("../manual/layout.md")),
    ("pages", include_str!("../manual/pages.md")),
    ("actions", include_str!("../manual/actions.md")),
    ("people", include_str!("../manual/people.md")),
    ("files", FILES_HERE),
    ("email", include_str!("../manual/email.md")),
    (
        "whatsapp_records",
        include_str!("../manual/whatsapp_records.md"),
    ),
];

/// Where the manual begins.
pub(crate) fn start() -> &'static str {
    START
}

/// What an AI is told before its first request.
pub(crate) fn briefing() -> &'static str {
    BRIEFING
}

/// What an AI is told when it reads one email thread.
pub(crate) fn reader() -> &'static str {
    READER
}

/// One topic of the manual. `None` when it has no topic with this name.
pub(crate) fn topic(name: &str, on_machine: bool) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("people") {
        return Some(if on_machine {
            PEOPLE_CLOUD
        } else {
            PEOPLE_HERE
        });
    }
    if name.eq_ignore_ascii_case("files") {
        return Some(if on_machine { FILES_CLOUD } else { FILES_HERE });
    }
    TOPICS
        .iter()
        .find(|(topic, _)| topic.eq_ignore_ascii_case(name))
        .map(|(_, text)| *text)
}

/// The names of the topics, as a sentence lists them.
pub(crate) fn topics() -> String {
    TOPICS.map(|(name, _)| name).join(", ")
}
