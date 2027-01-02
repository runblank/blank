//! Blank's tools for an AI: what each is called, what it takes and what it does.

use blank_core::{ItemState, ListViewKind, SheetRef, TodayItem, TurnNewest, TurnPreview, TurnTab};
use blank_db::{
    ActionTime, ChangeKind, CheckOutcome, Database, DryRun, DryRunCheck, DryRunStep, FactOutcome,
    MOST_READ_ROWS, MailSuggestionAdded, MigrationProposal, NewFact, NewProposal, Outcome,
    PersonState, ProposalStatus, ReadOutcome, Screen, ScreenContent, ScreenView,
};
use blank_editors::FileKind;
use blank_protocol::{LookAt, LookContent, LookSize, LookView, LookWorkspace};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::files::FileError;
use crate::{
    manual,
    person::Person,
    scheduled::files::{propose_file, propose_file_takes},
    scheduled::tools::{
        at_takes, reschedule, reschedule_takes, scheduled, scheduled_takes, time_of, waits_until,
        written as written_time,
    },
    shared::{ReadingPassInfo, Shared, StepTicked},
    tried::Tried,
    tried::TriedChanges,
    whatsapp::library,
};

/// How much a tool says at most, in characters. What is longer is cut, and the AI is told.
const MOST_SAID: usize = 80_000;

/// How many rows a read gives when the AI does not say.
const USUAL_ROWS: u32 = 100;

/// How many things a trial names one by one. The rest are counted.
const MOST_NAMED: usize = 40;

/// The longest title of a change, in bytes.
const MOST_TITLE: usize = 400;

/// The longest card, as JSON text, in bytes.
const MOST_CARD: usize = 16 * 1024;

/// The longest Postgres login name, in bytes.
const MOST_LOGIN: usize = 63;

/// How many row changes one proposal holds at most.
const MOST_CHANGES: usize = 200;

/// How many steps a plan holds at most.
const MOST_STEPS: usize = 12;

/// How long a step's name is at most, in characters.
const MOST_STEP_NAME: usize = 60;

/// How many checks one trial runs at most.
const MOST_CHECKS: usize = 50;

/// How many steps a tour holds at most.
const MOST_TOUR_STEPS: usize = 5;

/// How long a tour step's title is at most, in characters.
const MOST_TOUR_TITLE: usize = 40;

/// How long a tour step's words are at most, in characters.
const MOST_TOUR_WORDS: usize = 160;

/// The keys a row change may have. The engine knows one more, which sets what a table
/// fills by itself. That one is for undoing only, and an AI may not use it.
const CHANGE_KEYS: [&str; 7] = ["op", "table", "row", "key", "set", "as", "expect"];

/// What a tool says back to the AI.
pub(crate) struct Said {
    pub(crate) text: String,
    /// Whether the tool refused or failed. The AI is told so.
    pub(crate) refused: bool,
    /// Whether the tool put something on Today. The app is told to read it again.
    pub(crate) changed: bool,
    /// A picture to show with what the tool says, as base64 PNG.
    pub(crate) image: Option<String>,
}

impl Said {
    /// What a tool says when it did what was asked.
    pub(crate) fn yes(text: impl Into<String>) -> Said {
        Said {
            text: clip(text.into()),
            refused: false,
            changed: false,
            image: None,
        }
    }

    /// What a tool says when it put something on Today.
    pub(crate) fn changed(text: impl Into<String>) -> Said {
        Said {
            text: clip(text.into()),
            refused: false,
            changed: true,
            image: None,
        }
    }

    /// What a tool says when it did not, and why.
    pub(crate) fn no(why: impl Into<String>) -> Said {
        Said {
            text: clip(why.into()),
            refused: true,
            changed: false,
            image: None,
        }
    }

    /// What a tool says when it has a picture to show with its words.
    fn pictured(text: impl Into<String>, image: String) -> Said {
        Said {
            text: clip(text.into()),
            refused: false,
            changed: false,
            image: Some(image),
        }
    }
}

/// One tool, as an AI is told of it.
pub(crate) struct Tool {
    pub(crate) name: &'static str,
    /// What the tool is for, and when to use it.
    pub(crate) description: &'static str,
    /// What it takes, as a JSON schema.
    pub(crate) takes: fn() -> Value,
}

/// The tools, in the order an AI is told of them.
const TOOLS: &[Tool] = &[
    Tool {
        name: "guide",
        description: "The manual for working in this workspace. Call it first, without \
                      arguments: it says what a workspace is, what a person sees, and how \
                      to work here. With about it gives one topic in full: lists, sheets, \
                      facts, changes, rows, cards, scheduling, editing, layout, pages, \
                      actions, people or files. \
                      Read a topic before you write what it covers.",
        takes: guide_takes,
    },
    Tool {
        name: "workspace",
        description: "Reads what the workspace has. Without arguments it gives the map: every \
                      table with its columns and rules, the lists, the sheets, the facts the \
                      workspace handles, its other views and functions, and the sidebar with \
                      its groups. With show it gives one thing in full, as the SQL statements \
                      that make it. With tried it answers as the workspace would be after \
                      that change, and nothing is kept. Call it before you read rows or \
                      prepare a change.",
        takes: workspace_takes,
    },
    Tool {
        name: "read",
        description: "Runs one SQL query that reads the workspace and gives its rows, each as \
                      one JSON object on a line of its own. The query runs inside a read-only \
                      transaction as the person you work for: it sees what they may see and \
                      can change nothing. With as, it runs as that login instead, when the \
                      person you work for may act as them; the admin may act as anyone. Write \
                      every name with its schema, as in org.customers. With tried it answers \
                      as the workspace would be after that change, and nothing is kept. It \
                      gives 100 rows unless limit says otherwise, and never more than 500.",
        takes: read_takes,
    },
    Tool {
        name: "today",
        description: "Reads what the person's Today page holds right now: each row's number, how \
                      it stands (waiting, needs a look, held, failed or approved), its name and \
                      what it says it will do, the time a waiting row is set for, and when an \
                      approved row was approved. Rows that \
                      wait, need a look, are held or failed come first, then the rows approved \
                      most lately, at most twenty. Read it before you build on something you \
                      prepared earlier.",
        takes: today_takes,
    },
    Tool {
        name: "withdraw",
        description: "Takes a row that waits, needs a look or failed off Today for good, so it \
                      can no longer be approved or undone. With the number of an action that \
                      waits for its time it cancels that action. It changes nothing in the \
                      workspace. It refuses an approved row (the person undoes those \
                      themselves), a held row, an action that runs, a row already withdrawn \
                      and a number that is not there.",
        takes: withdraw_takes,
    },
    Tool {
        name: "scheduled",
        description: "Reads the person's actions with a time: what runs now, what was approved \
                      and waits for its time, and what ran lately, each with its number, its \
                      name and how it stands. Read it when the person talks about something \
                      that should happen later, and before you move or cancel one.",
        takes: scheduled_takes,
    },
    Tool {
        name: "reschedule",
        description: "Moves an action that waits for its time to another time, by its number. \
                      It needs no new yes: only the time changes. Use withdraw to cancel one. \
                      To change what it does, withdraw it and prepare it anew.",
        takes: reschedule_takes,
    },
    Tool {
        name: "plan",
        description: "Shows the person the steps of a longer piece of work before you start \
                      it, as a short list that Blank ticks off while you work. Give the steps \
                      in the order you will do them, each named in a few plain words for the \
                      person: what they will get, not how you make it. Use it when the work \
                      takes several parts, such as building a new workspace. A small request \
                      needs no plan. Give a step's number to try_change as step, and Blank \
                      ticks it when that try passes. Calling plan again replaces the list: a \
                      step that was done keeps its tick when its name is unchanged.",
        takes: plan_takes,
    },
    Tool {
        name: "try_change",
        description: "Tries a change to the workspace's structure and keeps nothing. up is the \
                      SQL script that makes the change and down the script that undoes it. A \
                      change that makes several things is tried in parts: give after, the \
                      number an earlier try answered with, and up and down for the new part \
                      alone, and Blank tries the part on top of everything that number stands \
                      for. rows, when given, are the row changes that go with the change, \
                      tried after up and before down, in the shape the guide on rows \
                      describes. checks, when given, are queries each run as one person after \
                      up and the rows, each thrown away after it runs: the guide on people \
                      says how to use them. With after you may leave up and down out and give \
                      only rows or checks, to test what you have built so far with sample \
                      records. step, when given, is the number of a step of your plan: Blank \
                      ticks it for the person when the try passes. Blank runs up, then the \
                      rows, then the checks, then down inside a transaction that is rolled \
                      back, and says what the change would add, remove or alter, what each \
                      check gave, or why the change cannot be used. Read the guide on changes \
                      first. Call this until the change passes. Its answer then ends with a \
                      number for what was tried: give that number to propose_change as tried, \
                      or to the next part as after.",
        takes: try_change_takes,
    },
    Tool {
        name: "propose_change",
        description: "Puts a change to the workspace's structure on Today, where it waits for \
                      a person's yes. Nothing changes until they approve, and they can undo \
                      it afterwards. Give tried, the number try_change answered with, in \
                      place of up, down and rows: Blank then proposes exactly what was tried, \
                      and you do not write the scripts again. For a change tried in parts, \
                      give the number of the last part: it stands for all of them. Send up, \
                      down and rows yourself only when you did not try the change, or when \
                      Blank says it no longer has it. rows, when given, are the row changes \
                      that go with the change: approving applies them after the change, and \
                      undoing takes them back before it, as one step with the change. Blank \
                      tries the change and the rows first, the way try_change does, and \
                      refuses what does not pass. With examples, give the number try_change \
                      answered with for sample rows tried on the change with no scripts: \
                      Blank tries those rows on the change again and keeps them with the \
                      row for the setup preview. With replaces, the new row takes the place \
                      of that waiting structure row and keeps the parts of its card and \
                      examples that you do not give, and add_examples gives example rows to \
                      put after them. card is what the row on Today says: read the guide on \
                      cards. With at, the change waits for that time once it is approved.",
        takes: propose_change_takes,
    },
    Tool {
        name: "propose_rows",
        description: "Puts changes to rows on Today as one row that waits for a person's yes: \
                      inserts, updates and deletes that are applied together when they \
                      approve, and put back when they undo. Blank tries them first and \
                      refuses what would not work. Read the guide on rows for how a change \
                      is written, and the guide on cards for the card. When the map lists a \
                      fact for what happened, record the fact instead. With at, the changes \
                      are made by Blank itself at that time once they are approved.",
        takes: propose_rows_takes,
    },
    Tool {
        name: "fact",
        description: "Records something that happened, such as a payment that arrived, so \
                      that the workspace's own rule for that kind of fact prepares what \
                      follows on Today. Use it when the map lists the kind under the facts \
                      the workspace handles, and read the rule first to see which values it \
                      reads. A kind without a rule is refused.",
        takes: fact_takes,
    },
    Tool {
        name: "look",
        description: "Shows you a picture of a screen as the person sees it: Today, a list, a \
                      list as its board, its calendar or its timeline, a list with its \
                      new-row form open, a sheet or a page. Use it when the \
                      person talks about how something looks or where something is, and \
                      after a change that adds or changes a screen has passed try_change, \
                      before you propose it. Give tried, the number try_change answered \
                      with, to see the screen as it would be after that change; nothing is \
                      kept. Without width and height the picture is the size of the \
                      person's own window. A look needs a window of Blank open, and each \
                      one costs a few seconds.",
        takes: look_takes,
    },
    Tool {
        name: "file_tools",
        description: "Lists the tools of the editor for one kind of file: sheet for Excel, \
                      word for Word, pdf for PDF. Each comes with its name, what it does and \
                      what it takes, and the answer names the folders you may use, the new \
                      folder of this request and the full path of each row you give in rows. \
                      Call it once for a kind before you use file_tool with that kind. \
                      Read the guide on files first. The first use of a kind on a computer \
                      downloads its editor, which can take a minute.",
        takes: file_tools_takes,
    },
    Tool {
        name: "file_tool",
        description: "Runs one tool of the editor for a kind of file, by the name \
                      file_tools gave, with the arguments that tool takes. Open the file \
                      by its full path, read before you change, and save: nothing is in the \
                      file until you save, and what you save is in the file at once, without \
                      waiting on Today. With rows it looks up each row's file first and \
                      names its full path. Older kinds can be read but not saved in place: to \
                      change one, save a copy as .xlsx or .docx beside it and say so.",
        takes: file_tool_takes,
    },
    Tool {
        name: "propose_file",
        description: "Puts an edit to a file on Today that should happen at a time. steps are \
                      the calls you would make with file_tool, from opening the file by its \
                      full path to saving it to the same path. They are tried at once on a \
                      copy, and what fails is refused with the editor's words. At its time \
                      Blank runs them all or none, as long as nobody changed the file since. \
                      For an edit now use file_tool. Read the guides on files and on \
                      scheduling first.",
        takes: propose_file_takes,
    },
];

/// The two tools only a reading has, after `workspace` and `read`.
const READING_TOOLS: &[Tool] = &[
    Tool {
        name: "suggest",
        description: "Puts the one suggestion for this thread on Today, waiting for a \
                      person's approval. Give a card and row changes as propose_rows takes \
                      them. When the changes do not work, says why, so you can try again. A \
                      later suggestion that works takes the place of an earlier one.",
        takes: propose_rows_takes,
    },
    Tool {
        name: "nothing",
        description: "Says no change is needed for this thread. Set drop_waiting to true when \
                      a suggestion waits on the thread and the newest email makes it void, to \
                      take that suggestion away.",
        takes: nothing_takes,
    },
];

/// What a session with an AI was opened for, which decides the tools it has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenFor {
    /// What a person asks for, with the library of WhatsApp for those who have it.
    Requests { whatsapp: bool },
    /// Reading one email thread.
    Thread,
    /// Reading one chat of WhatsApp.
    Chat,
}

impl OpenFor {
    fn tools(self) -> impl Iterator<Item = &'static Tool> {
        let all = matches!(self, OpenFor::Requests { .. });
        let thread: &[Tool] = match self {
            OpenFor::Thread => READING_TOOLS,
            _ => &[],
        };
        let whatsapp: &[Tool] = match self {
            OpenFor::Requests { whatsapp: true } | OpenFor::Chat => library::TOOLS,
            _ => &[],
        };
        TOOLS
            .iter()
            .filter(move |tool| all || matches!(tool.name, "workspace" | "read"))
            .chain(thread)
            .chain(whatsapp)
    }
}

/// The tools, as an AI's program is told of them.
pub(crate) fn list(open_for: OpenFor) -> Value {
    open_for
        .tools()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": (tool.takes)(),
            })
        })
        .collect()
}

/// Whether a tool with this name is open in this kind of session.
pub(crate) fn has_for(open_for: OpenFor, name: &str) -> bool {
    open_for.tools().any(|tool| tool.name == name)
}

/// Runs the tool named `name` with what it was called with. `actor` is the name the audit
/// log gives to whoever uses the tool, and `person` is whose request it works for.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn call(
    db: &Database,
    actor: &str,
    name: &str,
    given: Value,
    shared: &Shared,
    person: &Person,
    turn: Option<i64>,
    reading: Option<&ReadingPassInfo>,
) -> Said {
    match name {
        "guide" if reading.is_none() => guide(db, given, shared.on_machine()).await,
        "workspace" => workspace(db, given, person).await,
        "read" => read(db, given, reading, person).await,
        "today" => today(db, given).await,
        "withdraw" => withdraw(db, actor, given).await,
        "scheduled" => scheduled(db, given).await,
        "reschedule" => reschedule(shared, db, given).await,
        "plan" => plan(given, shared, person, turn),
        "try_change" => try_change(db, given, shared, person, turn).await,
        "propose_change" => propose_change(db, actor, given, person.tried(), turn).await,
        "propose_rows" => propose_rows(db, actor, given, turn).await,
        "suggest" => suggest(db, actor, given, reading).await,
        "nothing" => nothing(db, given, reading).await,
        "fact" => fact(db, actor, given).await,
        "look" => look(db, given, person).await,
        "file_tools" => file_tools(db, given, shared, turn, person.admin()).await,
        "file_tool" => file_tool(db, given, shared, turn, person.admin()).await,
        "propose_file" => propose_file(shared, person, db, actor, given, turn).await,
        _ => Said::no(format!("Blank has no tool named {name}.")),
    }
}

/// Reads what a tool was called with. When that is not what the tool takes, gives what
/// the tool says instead.
pub(crate) fn arguments<T: DeserializeOwned>(given: Value) -> Result<T, Said> {
    serde_json::from_value(given)
        .map_err(|error| Said::no(format!("The arguments are not right: {error}")))
}

/// What a tool says when Blank itself could not do its part.
pub(crate) fn broke(error: anyhow::Error) -> Said {
    // Only what Blank was doing is logged. The rest may hold what the AI wrote.
    tracing::warn!(doing = %error, "a tool could not do its part");
    Said::no(format!("Blank could not do that: {error:#}"))
}

/// Cuts what a tool says to what an AI can take in, and says so when it does.
fn clip(mut text: String) -> String {
    if let Some((at, _)) = text.char_indices().nth(MOST_SAID) {
        text.truncate(at);
        text.push_str("\n(The rest was cut: it is too long to give whole.)");
    }
    text
}

/// Checks a text an AI wrote before Blank takes it: it must say something, be no longer
/// than `most` bytes when that is given, and hold no character the database cannot keep.
fn written(what: &str, text: &str, most: Option<usize>) -> Result<(), Said> {
    if text.trim().is_empty() {
        return Err(Said::no(format!("{what} is empty.")));
    }
    if let Some(most) = most
        && text.len() > most
    {
        return Err(Said::no(format!(
            "{what} is too long. Blank takes up to {most} bytes."
        )));
    }
    if text.contains('\0') {
        return Err(Said::no(format!(
            "{what} holds a character that cannot be kept."
        )));
    }
    Ok(())
}

/// Checks a login name a tool was given: it must say something, be at most 63 bytes and
/// hold no character the database cannot keep.
fn checked_login(what: &str, text: &str) -> Result<String, Said> {
    let login = text.trim();
    if login.is_empty() {
        return Err(Said::no(format!("{what} is empty.")));
    }
    if login.len() > MOST_LOGIN {
        return Err(Said::no(format!(
            "{what} is too long. A login is at most {MOST_LOGIN} bytes."
        )));
    }
    if login.contains('\0') {
        return Err(Said::no(format!(
            "{what} holds a character that cannot be kept."
        )));
    }
    Ok(login.to_string())
}

/// What the `workspace` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceAsked {
    #[serde(default)]
    show: Option<String>,
    #[serde(default)]
    tried: Option<i64>,
}

fn workspace_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "show": {
                "type": "string",
                "description": "The name of one thing to see in full, as the map writes it: \
                                a table, a view, a function or a type. Leave it out for the map.",
            },
            "tried": {
                "type": "integer",
                "minimum": 1,
                "description": "The number try_change answered with. Answers as the \
                                workspace would be after that change, and nothing is kept.",
            },
        },
        "additionalProperties": false,
    })
}

/// Gives the workspace's map, or one of its things in full.
async fn workspace(db: &Database, given: Value, person: &Person) -> Said {
    let asked: WorkspaceAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let show = asked.show.as_deref().map(str::trim).unwrap_or_default();
    // The map writes a name with its schema, and a function with what it takes.
    let name = show.strip_prefix("org.").unwrap_or(show);
    let name = name.split('(').next().unwrap_or(name);
    let name = name.trim().trim_matches('"');
    if let Some(number) = asked.tried {
        let Some(kept) = person.tried().get(number) else {
            return Said::no(format!(
                "Blank no longer keeps the change tried as {number}, so there is no workspace."
            ));
        };
        let rows = kept.rows_for_preview();
        if show.is_empty() {
            return match db.workspace_map_in_trial(kept.up.clone(), rows).await {
                Ok(Ok(map)) => Said::yes(map),
                Ok(Err(reason)) => Said::no(reason),
                Err(error) => broke(error),
            };
        }
        return match db
            .workspace_item_in_trial(name.to_string(), kept.up.clone(), rows)
            .await
        {
            Ok(Ok(Some(item))) => Said::yes(item),
            Ok(Ok(None)) => Said::yes(format!("The workspace has nothing named {name}.")),
            Ok(Err(reason)) => Said::no(reason),
            Err(error) => broke(error),
        };
    }
    if show.is_empty() {
        return match db.workspace_map().await {
            Ok(map) => Said::yes(map + &library::tables(db).await),
            Err(error) => broke(error),
        };
    }
    if let Some(table) = show.strip_prefix("whatsapp.") {
        return match db.whatsapp_tables(&[table]).await {
            Ok(Some(table)) => Said::yes(table),
            Ok(None) => Said::yes(format!("The workspace has nothing named {show}.")),
            Err(error) => broke(error),
        };
    }
    match db.workspace_item(name).await {
        Ok(Some(item)) => Said::yes(item),
        Ok(None) => Said::yes(format!("The workspace has nothing named {name}.")),
        Err(error) => broke(error),
    }
}

/// What the `guide` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuideAsked {
    #[serde(default)]
    about: Option<String>,
}

fn guide_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "about": {
                "type": "string",
                "description": "One topic: lists, sheets, facts, changes, rows, cards, \
                                scheduling, editing, layout, pages, actions, people or \
                                files. Leave it out for where the manual begins.",
            },
        },
        "additionalProperties": false,
    })
}

/// Gives the manual: where it begins, or one of its topics.
async fn guide(db: &Database, given: Value, on_machine: bool) -> Said {
    let asked: GuideAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let about = asked.about.as_deref().map(str::trim).unwrap_or_default();
    if about.is_empty() {
        return Said::yes(manual::start());
    }
    if about.eq_ignore_ascii_case("whatsapp") && library::opens(db).await {
        return Said::yes(library::start());
    }
    match manual::topic(about, on_machine) {
        Some(text) => Said::yes(text),
        None => Said::no(format!(
            "The guide has no topic named {about}. Its topics are {}.",
            manual::topics()
        )),
    }
}

/// What the `read` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadAsked {
    sql: String,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default, rename = "as")]
    as_login: Option<String>,
    #[serde(default)]
    tried: Option<i64>,
}

fn read_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "sql": {
                "type": "string",
                "description": "One query that gives rows: a SELECT, or a WITH that ends in one.",
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MOST_READ_ROWS,
                "description": "The most rows to give. 100 when left out.",
            },
            "as": {
                "type": "string",
                "maxLength": MOST_LOGIN,
                "description": "A person's login, such as priya, to read as them instead of \
                                the person you work for.",
            },
            "tried": {
                "type": "integer",
                "minimum": 1,
                "description": "The number try_change answered with. Answers as the \
                                workspace would be after that change, and nothing is kept.",
            },
        },
        "required": ["sql"],
        "additionalProperties": false,
    })
}

/// Runs one query that reads the workspace, and gives its rows.
async fn read(
    db: &Database,
    given: Value,
    reading: Option<&ReadingPassInfo>,
    person: &Person,
) -> Said {
    let asked: ReadAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    if let Err(said) = written("The query", &asked.sql, None) {
        return said;
    }
    let as_login = match asked.as_login.as_deref() {
        Some(login) => match checked_login("The login for as", login) {
            Ok(login) => {
                if let Some(reading) = reading
                    && login != reading.person
                {
                    return Said::no("A reading reads only as the person whose mailbox it is.");
                }
                if reading.is_some() { None } else { Some(login) }
            }
            Err(said) => return said,
        },
        None => None,
    };
    let limit = asked.limit.unwrap_or(USUAL_ROWS).clamp(1, MOST_READ_ROWS);
    let from_whatsapp = asked.sql.to_lowercase().contains("whatsapp");
    let outcome = match asked.tried {
        Some(number) => {
            let Some(kept) = person.tried().get(number) else {
                return Said::no(format!(
                    "Blank no longer keeps the change tried as {number}, so there is no reading."
                ));
            };
            match db
                .read_rows_in_trial(
                    kept.up.clone(),
                    kept.rows_for_preview(),
                    asked.sql,
                    limit,
                    as_login,
                )
                .await
            {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(reason)) => return Said::no(reason),
                Err(error) => return broke(error),
            }
        }
        None => match db.read_rows(asked.sql, limit, as_login).await {
            Ok(outcome) => outcome,
            Err(error) => return broke(error),
        },
    };
    match outcome {
        ReadOutcome::Rows(read) => {
            if read.rows.is_empty() {
                return Said::yes("(no rows)");
            }
            let mut text = read.rows.join("\n");
            if read.more {
                text.push_str(&format!(
                    "\n(There are more rows. These are the first {}.)",
                    read.rows.len()
                ));
            }
            if read.cut {
                text.push_str("\n(A row was too long and was cut, so it is not whole JSON.)");
            }
            if from_whatsapp {
                text = library::as_customers_words(&text);
            }
            Said::yes(text)
        }
        ReadOutcome::Refused(why) => Said::no(format!("The query was refused: {why}")),
    }
}

/// What the `today` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TodayAsked {}

fn today_takes() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false,
    })
}

/// Reads what the person's Today page shows right now, as plain text.
async fn today(db: &Database, given: Value) -> Said {
    if let Err(said) = arguments::<TodayAsked>(given) {
        return said;
    }
    let items = match db.today().await {
        Ok(items) => items,
        Err(error) => return broke(error),
    };
    tracing::info!(tool = "today", rows = items.len(), "the AI read Today");
    Said::yes(today_text(&items, |at| written_time(db, at)))
}

/// The words the `today` tool gives for the rows Today shows. `written` writes the time of a
/// row that should happen later.
fn today_text(items: &[TodayItem], written: impl Fn(i64) -> String) -> String {
    if items.is_empty() {
        return "Today is empty.".to_string();
    }
    items
        .iter()
        .map(|item| {
            let state = match item.state {
                ItemState::Waiting => "waiting",
                ItemState::NeedsLook => "needs a look",
                ItemState::Held => "held",
                ItemState::Failed => "failed",
                ItemState::Approved => "approved",
            };
            let mut line = format!("#{} {state}: {} — {}", item.id, item.name, item.plan);
            if item.state == ItemState::Approved
                && let Some(approved) = &item.approved
            {
                line.push_str(&format!(" (approved {approved})"));
            }
            if let Some(at) = item.at.filter(|_| item.asks()) {
                line.push_str(&format!(" (set for {})", written(at)));
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the `plan` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanAsked {
    #[serde(default)]
    steps: Vec<String>,
}

fn plan_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "steps": {
                "type": "array",
                "minItems": 1,
                "maxItems": MOST_STEPS,
                "items": {
                    "type": "string",
                    "maxLength": MOST_STEP_NAME,
                },
                "description": "The steps in the order you will do them, each a few plain \
                                words for the person, such as Customers and orders. Up to \
                                12, each up to 60 characters.",
            },
        },
        "required": ["steps"],
        "additionalProperties": false,
    })
}

/// Shows the person the plan of the turn this call belongs to, and keeps the tick of a
/// step whose name was done before.
fn plan(given: Value, shared: &Shared, person: &Person, turn: Option<i64>) -> Said {
    let asked: PlanAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let names = match plan_names(asked.steps) {
        Ok(names) => names,
        Err(said) => return said,
    };
    let Some(turn) = turn else {
        return Said::no("No request is under way, so Blank's tools are closed.");
    };
    let n = names.len();
    if person.set_plan(turn, names) {
        shared.tell_person(person);
    }
    Said::yes(format!(
        "The person now sees these {n} steps. Give a step's number to try_change as step, \
         and Blank ticks it when that try passes."
    ))
}

/// Checks the steps of a plan and gives their names, trimmed, or what to say about them.
fn plan_names(steps: Vec<String>) -> Result<Vec<String>, Said> {
    if steps.is_empty() {
        return Err(Said::no("A plan needs at least one step."));
    }
    if steps.len() > MOST_STEPS {
        return Err(Said::no(format!(
            "That is {} steps. A plan has up to {MOST_STEPS}.",
            steps.len()
        )));
    }
    let mut names: Vec<String> = Vec::with_capacity(steps.len());
    for (at, step) in steps.iter().enumerate() {
        let i = at + 1;
        let name = step.trim();
        if name.is_empty() {
            return Err(Said::no(format!("Step {i} has no name.")));
        }
        if name.chars().count() > MOST_STEP_NAME {
            return Err(Said::no(format!(
                "Step {i} is too long. A step's name has up to {MOST_STEP_NAME} characters."
            )));
        }
        if name.contains('\n') || name.contains('\r') {
            return Err(Said::no(format!("Step {i} must be one line.")));
        }
        if let Some(earlier) = names.iter().position(|known| known == name) {
            return Err(Said::no(format!(
                "Steps {} and {i} have the same name.",
                earlier + 1
            )));
        }
        names.push(name.to_string());
    }
    Ok(names)
}

/// What the `withdraw` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WithdrawAsked {
    row: i64,
}

fn withdraw_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "row": {
                "type": "integer",
                "minimum": 1,
                "description": "The row's number, as today gives it.",
            },
        },
        "required": ["row"],
        "additionalProperties": false,
    })
}

/// Takes a row that waits, needs a look or failed off Today for good.
async fn withdraw(db: &Database, actor: &str, given: Value) -> Said {
    let asked: WithdrawAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let row = asked.row;
    match db.withdraw_proposal(row, actor).await {
        Ok(decided) => match decided.outcome {
            Outcome::Done => {
                tracing::info!(tool = "withdraw", row, "the AI withdrew a row from Today");
                Said::changed(format!(
                    "Row {row} is off for good. It cannot be approved or undone, and it will \
                     not run."
                ))
            }
            Outcome::Failed(reason) => {
                tracing::info!(tool = "withdraw", row, "a row on Today was left as it was");
                Said::no(reason)
            }
        },
        Err(error) => broke(error),
    }
}

/// The two scripts of a change to the structure, the row changes that go with it and the
/// checks to run after them. With `after` the scripts may be left out: the change then
/// stands on what was tried before.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeAsked {
    #[serde(default)]
    up: Option<String>,
    #[serde(default)]
    down: Option<String>,
    #[serde(default)]
    after: Option<i64>,
    #[serde(default)]
    step: Option<i64>,
    #[serde(default)]
    rows: Option<Vec<Value>>,
    #[serde(default)]
    checks: Option<Vec<CheckAsked>>,
}

/// One query to run as one person after a change and its rows.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckAsked {
    #[serde(rename = "as")]
    as_login: String,
    sql: String,
}

fn try_change_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "up": {
                "type": "string",
                "description": "The SQL script that makes the change.",
            },
            "down": {
                "type": "string",
                "description": "The SQL script that undoes it and leaves the workspace \
                                exactly as it was.",
            },
            "after": {
                "type": "integer",
                "minimum": 1,
                "description": "The number an earlier try_change answered with. This try then \
                                runs on top of everything that number stands for, and up and \
                                down hold the new part alone.",
            },
            "step": {
                "type": "integer",
                "minimum": 1,
                "description": "The number of the step of your plan that this try finishes, \
                                counted from 1. Blank ticks it when the try passes.",
            },
            "rows": rows_takes(),
            "checks": checks_takes(),
        },
        "additionalProperties": false,
    })
}

/// What the optional `checks` argument of a trial takes: queries to run after up and the
/// rows, each as one person and each thrown away after it runs.
fn checks_takes() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "maxItems": MOST_CHECKS,
        "description": "Queries to run after up and the rows, each as one person and each \
                        thrown away after it runs.",
        "items": {
            "type": "object",
            "properties": {
                "as": {
                    "type": "string",
                    "maxLength": MOST_LOGIN,
                    "description": "The person's login, such as priya.",
                },
                "sql": {
                    "type": "string",
                    "description": "One SELECT, or one INSERT, UPDATE or DELETE with \
                                    RETURNING.",
                },
            },
            "required": ["as", "sql"],
            "additionalProperties": false,
        },
    })
}

/// What the optional `rows` argument of the change tools takes: the row changes in the
/// shape `propose_rows` takes them.
fn rows_takes() -> Value {
    row_changes_takes(
        "Row changes that go with the structure change, applied after it when the person \
         approves and taken back before it when they undo. The guide on rows says how one \
         is written.",
    )
}

/// What the optional `add_examples` argument of `propose_change` takes: example rows in
/// the shape `rows` takes them.
fn add_examples_takes() -> Value {
    row_changes_takes(
        "Example rows to add after any already kept, for a new list the person asked for. \
         Goes with replaces.",
    )
}

/// A list of row changes in the shape `propose_rows` takes them, with `description` saying
/// what the list is for.
fn row_changes_takes(description: &str) -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "maxItems": MOST_CHANGES,
        "description": description,
        "items": {
            "type": "object",
            "properties": {
                "op": { "type": "string", "enum": ["insert", "update", "delete"] },
                "table": {
                    "type": "string",
                    "description": "The table's name, without org.",
                },
                "row": {
                    "type": "object",
                    "description": "For an insert: the columns and their values.",
                },
                "key": {
                    "type": "object",
                    "description": "For an update or a delete: the row's primary key.",
                },
                "set": {
                    "type": "object",
                    "description": "For an update: the columns to change, with their \
                                    new values.",
                },
                "as": {
                    "type": "string",
                    "description": "A name for the row this change touches, for a \
                                    later change to refer to.",
                },
                "expect": {
                    "type": "object",
                    "description": "For an update or a delete: values the row must \
                                    still hold when the person approves.",
                },
            },
            "required": ["op", "table"],
        },
    })
}

/// Checks the optional row changes a change tool was given and gives them as JSON text,
/// or `None` when it was given none.
fn optional_rows(rows: Option<Vec<Value>>) -> Result<Option<String>, Said> {
    rows.map(changes_text).transpose()
}

/// Checks the optional checks a trial was given and gives them to run, or `None` when it
/// was given none.
fn optional_checks(checks: Option<Vec<CheckAsked>>) -> Result<Option<Vec<DryRunCheck>>, Said> {
    let Some(checks) = checks else {
        return Ok(None);
    };
    if checks.is_empty() {
        return Err(Said::no("There are no checks to run."));
    }
    if checks.len() > MOST_CHECKS {
        return Err(Said::no(format!(
            "That is {} checks. One trial runs up to {MOST_CHECKS}.",
            checks.len()
        )));
    }
    let mut ready = Vec::with_capacity(checks.len());
    for (at, check) in checks.into_iter().enumerate() {
        let as_login = checked_login(&format!("The login for check {}", at + 1), &check.as_login)?;
        written(&format!("The query of check {}", at + 1), &check.sql, None)?;
        ready.push(DryRunCheck {
            as_login,
            sql: check.sql,
        });
    }
    Ok(Some(ready))
}

/// Tries a change to the structure and its undo, with any row changes that go with it,
/// and says what the change would do. A change that passes is kept for a short time under
/// a number, so that it can be proposed without its scripts sent again. With `after`, a
/// new part is tried on top of everything an earlier try stands for.
async fn try_change(
    db: &Database,
    given: Value,
    shared: &Shared,
    person: &Person,
    turn: Option<i64>,
) -> Said {
    let tried = person.tried();
    let asked: ChangeAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let after = asked.after;
    let step = asked.step;
    let scripts_given = asked.up.is_some() || asked.down.is_some();
    if scripts_given && asked.up.is_some() != asked.down.is_some() {
        return Said::no(if after.is_some() {
            "Give up and down together."
        } else {
            "Give the up and down scripts. Only a try with after may leave them out."
        });
    }
    if !scripts_given && after.is_none() {
        return Said::no("Give the up and down scripts. Only a try with after may leave them out.");
    }
    if !scripts_given && asked.rows.is_none() && asked.checks.is_none() {
        return Said::no("There is nothing to try. Give up and down, rows or checks.");
    }
    let scripts = match (asked.up, asked.down) {
        (Some(up), Some(down)) => {
            if let Err(said) = scripts(&up, &down) {
                return said;
            }
            Some((up, down))
        }
        _ => None,
    };
    let rows = match optional_rows(asked.rows) {
        Ok(rows) => rows,
        Err(said) => return said,
    };
    let checks = match optional_checks(asked.checks) {
        Ok(checks) => checks,
        Err(said) => return said,
    };
    let Some(after) = after else {
        let (up, down) = scripts.expect("scripts are given without after");
        let trial = match (checks, &rows) {
            (Some(checks), _) => {
                db.dry_run_with_checks(up.clone(), down.clone(), rows.clone(), checks)
                    .await
            }
            (None, Some(rows)) => {
                db.dry_run_with_rows(up.clone(), down.clone(), rows.clone())
                    .await
            }
            (None, None) => db.dry_run(up.clone(), down.clone()).await,
        };
        return match trial {
            Ok(trial) => match trial.problem() {
                Some(problem) => Said::no(refused_change(&problem, &trial)),
                None => {
                    let has_rows = rows.is_some();
                    let number = tried.keep(Tried {
                        up,
                        down,
                        rows,
                        examples: None,
                        setup_rows: None,
                    });
                    show_preview(db, shared, person, turn, number).await;
                    let mut text = format!(
                        "The change works, and its undo puts everything back.\n{}\nTried as \
                         {number}. To put it on Today call propose_change with tried set to \
                         {number}, a title and a card. Do not send the scripts again.",
                        with_checks(&would(&trial), &trial)
                    );
                    if !has_rows {
                        text.push_str(&format!(
                            " To build more on top of it first, call try_change with after set to \
                             {number} and the new part alone."
                        ));
                    }
                    add_step(&mut text, shared, person, turn, step);
                    Said::yes(text)
                }
            },
            Err(error) => broke(error),
        };
    };
    let Some(kept) = tried.get(after) else {
        return Said::no(format!(
            "Blank no longer has the change tried as {after}. Start again with the first \
             part, without after."
        ));
    };
    if kept.rows.is_some() {
        return Said::no(format!(
            "Nothing can be built on {after}: it carries row changes. Build on the number \
             before it, and give rows with the last part only."
        ));
    }
    let Some((up, down)) = scripts else {
        let Some(rows) = rows else {
            let trial = match db
                .dry_run_with_before(kept.up.clone(), NO_CHANGE, NO_CHANGE, None, checks)
                .await
            {
                Ok(trial) => trial,
                Err(error) => return broke(error),
            };
            if let Some(problem) = trial.problem() {
                return Said::no(after_failure(&problem, &trial, after));
            }
            let mut text = format!("The checks ran on top of {after}.");
            if let Some(block) = checks_block(&trial) {
                text.push('\n');
                text.push_str(&block);
            }
            text.push_str(&format!(
                "\nNothing new was tried, so there is no new number. Go on with {after}."
            ));
            add_step(&mut text, shared, person, turn, step);
            return Said::yes(text);
        };
        let trial = match db
            .dry_run_with_before(
                kept.up.clone(),
                NO_CHANGE,
                NO_CHANGE,
                Some(rows.clone()),
                checks,
            )
            .await
        {
            Ok(trial) => trial,
            Err(error) => return broke(error),
        };
        if let Some(problem) = trial.problem() {
            return Said::no(after_failure(&problem, &trial, after));
        }
        let number = tried.keep(Tried {
            up: kept.up.clone(),
            down: kept.down.clone(),
            rows: Some(rows),
            examples: kept.examples.clone(),
            setup_rows: kept.setup_rows.clone(),
        });
        let mut text = format!("The rows work on top of {after}.");
        if let Some(block) = checks_block(&trial) {
            text.push('\n');
            text.push_str(&block);
        }
        text.push_str(&format!(
            "\nTried as {number}: everything {after} stands for, with these rows. Nothing can be \
             built on {number}. If the rows are samples, go on with {after} and propose {after}: \
             the rows are then left out."
        ));
        add_step(&mut text, shared, person, turn, step);
        return Said::yes(text);
    };
    let trial = match db
        .dry_run_with_before(
            kept.up.clone(),
            up.clone(),
            down.clone(),
            rows.clone(),
            checks,
        )
        .await
    {
        Ok(trial) => trial,
        Err(error) => return broke(error),
    };
    if let Some(problem) = trial.problem() {
        return Said::no(after_failure(&problem, &trial, after));
    }
    let has_rows = rows.is_some();
    let number = tried.keep(Tried {
        up: join_scripts(&kept.up, &up),
        down: join_scripts(&down, &kept.down),
        rows,
        examples: kept.examples.clone(),
        setup_rows: kept.setup_rows.clone(),
    });
    show_preview(db, shared, person, turn, number).await;
    let mut text = format!(
        "This part works on top of {after}, and its undo puts everything back as {after} \
         left it.\n{}\nTried as {number}: everything {after} stands for, and this part. To \
         put it all on Today call propose_change with tried set to {number}, a title and a \
         card. Do not send any part again.",
        with_checks(&would(&trial), &trial)
    );
    if !has_rows {
        text.push_str(&format!(
            " To build more on top of it first, call try_change with after set to {number} \
             and the new part alone."
        ));
    }
    add_step(&mut text, shared, person, turn, step);
    Said::yes(text)
}

/// Works out how the workspace would look after the change kept as `number` and puts that
/// preview on the turn. A failure is logged and leaves the turn's preview as it was.
async fn show_preview(
    db: &Database,
    shared: &Shared,
    person: &Person,
    turn: Option<i64>,
    number: i64,
) {
    let Some(turn) = turn else {
        return;
    };
    let Some(kept) = person.tried().get(number) else {
        tracing::warn!(
            turn,
            tried = number,
            "the tried change whose workspace preview was to be read is gone"
        );
        return;
    };
    match build_preview(db, person, turn, &kept.up).await {
        Ok(preview) => {
            if person.set_preview(turn, preview) {
                shared.tell_person(person);
            }
        }
        Err(reason) => tracing::warn!(
            turn,
            tried = number,
            %reason,
            "the workspace preview of a tried change could not be read"
        ),
    }
}

/// Reads how the workspace would look after `up`, using `turn`'s earlier preview to tell
/// which list or page is newest.
async fn build_preview(
    db: &Database,
    person: &Person,
    turn: i64,
    up: &str,
) -> Result<TurnPreview, String> {
    let after = read_screen_in_trial(db, up, Screen::Today).await?;
    let lists = after.workspace.lists;
    let pages = after.workspace.pages;
    let earlier = person.turn_preview(turn);
    let (earlier_newest, known_lists, known_pages) = match &earlier {
        Some(preview) => (
            preview.newest.clone(),
            preview
                .lists
                .iter()
                .map(|tab| tab.id.clone())
                .collect::<Vec<_>>(),
            preview
                .pages
                .iter()
                .map(|tab| tab.id.clone())
                .collect::<Vec<_>>(),
        ),
        None => {
            let now = match db.screen(Screen::Today).await {
                Ok(Ok(content)) => content,
                Ok(Err(problem)) => return Err(problem.sentence()),
                Err(error) => return Err(format!("{error:#}")),
            };
            (
                None,
                now.workspace
                    .lists
                    .iter()
                    .map(|list| list.id.clone())
                    .collect::<Vec<_>>(),
                now.workspace
                    .pages
                    .iter()
                    .map(|page| page.id.clone())
                    .collect::<Vec<_>>(),
            )
        }
    };
    let mut picked: Option<(String, Screen)> = None;
    for list in &lists {
        if !known_lists.contains(&list.id) {
            picked = Some((
                list.id.clone(),
                Screen::List {
                    list: list.id.clone(),
                    view: None,
                    month: None,
                    week: None,
                },
            ));
        }
    }
    for page in &pages {
        if !known_pages.contains(&page.id) {
            picked = Some((
                page.id.clone(),
                Screen::Page {
                    page: page.id.clone(),
                },
            ));
        }
    }
    let newest = match picked {
        Some((id, screen)) => Some(newest_of(db, up, id, screen).await?),
        None => match earlier_newest {
            Some(TurnNewest::List { id, .. }) => {
                let (shown, screen) = (
                    id.clone(),
                    Screen::List {
                        list: id,
                        view: None,
                        month: None,
                        week: None,
                    },
                );
                Some(newest_of(db, up, shown, screen).await?)
            }
            Some(TurnNewest::Page { id, .. }) => {
                let (shown, screen) = (id.clone(), Screen::Page { page: id });
                Some(newest_of(db, up, shown, screen).await?)
            }
            None => None,
        },
    };
    Ok(TurnPreview {
        lists: lists
            .into_iter()
            .map(|list| TurnTab {
                id: list.id,
                name: list.name,
                group: list.group,
                order: list.order,
            })
            .collect(),
        pages: pages
            .into_iter()
            .map(|page| TurnTab {
                id: page.id,
                name: page.name,
                group: page.group,
                order: page.order,
            })
            .collect(),
        newest,
    })
}

/// Reads one screen as it would be after `up`.
async fn read_screen_in_trial(
    db: &Database,
    up: &str,
    screen: Screen,
) -> Result<ScreenContent, String> {
    match db.screen_in_trial(up.to_string(), None, screen).await {
        Ok(Ok(content)) => Ok(content),
        Ok(Err(problem)) => Err(problem.sentence()),
        Err(error) => Err(format!("{error:#}")),
    }
}

/// Reads what the newest list or page shows after `up`.
async fn newest_of(
    db: &Database,
    up: &str,
    id: String,
    screen: Screen,
) -> Result<TurnNewest, String> {
    let content = read_screen_in_trial(db, up, screen).await?;
    match content.view {
        ScreenView::List { page, .. } => Ok(TurnNewest::List {
            id,
            columns: page
                .columns
                .into_iter()
                .map(|column| {
                    if column.label.is_empty() {
                        column.name
                    } else {
                        column.label
                    }
                })
                .collect(),
        }),
        ScreenView::Page(page) => Ok(TurnNewest::Page {
            id,
            rows: page.rows.iter().map(|row| row.len()).collect(),
        }),
        _ => Err(format!(
            "the newest screen {id} was not the list or page it named"
        )),
    }
}

/// Joins two scripts so that running the result runs `first` and then `second`, whether or
/// not `first` ends with a semicolon or inside a comment line.
fn join_scripts(first: &str, second: &str) -> String {
    format!("{first}\n;\n{second}")
}

/// Ticks a step of the turn's plan when `step` was given and adds what happened to `text`.
fn add_step(
    text: &mut String,
    shared: &Shared,
    person: &Person,
    turn: Option<i64>,
    step: Option<i64>,
) {
    let Some(step) = step else {
        return;
    };
    let ticked = person.tick_step(turn, step);
    if matches!(ticked, StepTicked::Ticked) {
        shared.tell_person(person);
    }
    let line = match ticked {
        StepTicked::Ticked => format!("Step {step} of your plan is ticked."),
        StepTicked::NoSuchStep => format!("Your plan has no step {step}, so none was ticked."),
        StepTicked::NoPlan => "You gave no plan, so no step was ticked.".to_string(),
    };
    text.push('\n');
    text.push_str(&line);
}

/// The script run in place of a new part's scripts when only rows or checks are tried.
const NO_CHANGE: &str = "SELECT 1";

/// What a try with `after` says when one of its scripts, its undo or its rows fails.
fn after_failure(problem: &str, trial: &DryRun, after: i64) -> String {
    let said = refused_change(problem, trial);
    if matches!(
        trial.failure.as_ref().map(|failure| failure.step),
        Some(DryRunStep::Before)
    ) {
        format!(
            "{said}\nThe workspace has changed since {after} was tried. Start again with the \
             first part, without after."
        )
    } else {
        format!(
            "{said}\nNothing of this try was kept. {after} still stands: send only this part \
             again, with after set to {after}."
        )
    }
}

/// Checks the two scripts of a change before Blank tries them.
fn scripts(up: &str, down: &str) -> Result<(), Said> {
    written("The up script", up, None)?;
    written("The down script", down, None)
}

/// What a change would do to the structure, one thing on a line.
fn would(trial: &DryRun) -> String {
    if trial.changes.is_empty() {
        return "It would change nothing in the workspace's structure.".to_string();
    }
    let mut lines = vec!["It would:".to_string()];
    for change in trial.changes.iter().take(MOST_NAMED) {
        let verb = match change.change {
            ChangeKind::Added => "add",
            ChangeKind::Removed => "remove",
            ChangeKind::Altered => "alter",
        };
        lines.push(format!("- {verb} {} {}", change.kind, change.name));
    }
    if trial.changes.len() > MOST_NAMED {
        lines.push(format!("- and {} more", trial.changes.len() - MOST_NAMED));
    }
    lines.join("\n")
}

/// Why a change cannot be used, with what it would have done when the trial got that far.
fn refused_change(problem: &str, trial: &DryRun) -> String {
    let mut text = if trial.changes.is_empty() {
        problem.to_string()
    } else {
        format!("{problem}\n{}", would(trial))
    };
    text = with_checks(&text, trial);
    text
}

/// What a change would do with what its checks gave, when checks ran.
fn with_checks(would: &str, trial: &DryRun) -> String {
    match checks_block(trial) {
        Some(checks) => format!("{would}\n{checks}"),
        None => would.to_string(),
    }
}

/// The lines a trial gives for its checks, in the order they ran, or `None` when no check
/// ran.
fn checks_block(trial: &DryRun) -> Option<String> {
    if trial.checks.is_empty() {
        return None;
    }
    let mut lines =
        vec!["Checks, each run as its person after the change and then thrown away:".to_string()];
    for check in &trial.checks {
        lines.push(format!("As {}:", check.as_login));
        match &check.outcome {
            CheckOutcome::Rows(read) => {
                if read.rows.is_empty() {
                    lines.push("(no rows)".to_string());
                } else {
                    lines.extend(read.rows.iter().cloned());
                    if read.more {
                        lines.push("(There are more rows. These are the first 20.)".to_string());
                    }
                }
            }
            CheckOutcome::Refused(why) => lines.push(format!("Refused: {why}")),
        }
    }
    Some(lines.join("\n"))
}

/// What the `propose_change` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeChangeAsked {
    title: String,
    #[serde(default)]
    tried: Option<i64>,
    #[serde(default)]
    up: Option<String>,
    #[serde(default)]
    down: Option<String>,
    card: Value,
    #[serde(default)]
    rows: Option<Vec<Value>>,
    #[serde(default)]
    examples: Option<i64>,
    #[serde(default)]
    replaces: Option<i64>,
    #[serde(default)]
    add_examples: Option<Vec<Value>>,
    #[serde(default)]
    at: Option<String>,
}

fn propose_change_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": {
                "type": "string",
                "description": "One plain sentence for the record: Add a list of suppliers.",
            },
            "tried": {
                "type": "integer",
                "minimum": 1,
                "description": "The number try_change answered with for a change that \
                                passed. For a change tried in parts, the number of the last \
                                part. Leave out up, down and rows when you give it.",
            },
            "up": {
                "type": "string",
                "description": "The SQL script that makes the change.",
            },
            "down": {
                "type": "string",
                "description": "The SQL script that undoes it and leaves the workspace \
                                exactly as it was.",
            },
            "rows": rows_takes(),
            "examples": {
                "type": "integer",
                "minimum": 1,
                "description": "The number try_change answered with for sample rows tried \
                                on the change with no scripts. Blank tries those rows on the \
                                change again and keeps them for the setup preview.",
            },
            "replaces": {
                "type": "integer",
                "minimum": 1,
                "description": "The number of the waiting row on Today that this change \
                                takes the place of. Only a waiting structure change can be \
                                replaced.",
            },
            "add_examples": add_examples_takes(),
            "card": propose_card_takes(),
            "at": at_takes(),
        },
        "required": ["title", "card"],
        "additionalProperties": false,
    })
}

/// What a card is when proposing a structure change: it needs name and plan, except that a
/// replacement may give only the keys that change.
fn propose_card_takes() -> Value {
    json!({
        "type": "object",
        "description": "What the row on Today says, written for a person who is not \
                        technical. It needs name and plan, and with replaces may hold only \
                        the keys that change. The guide on cards lists the rest.",
        "properties": {
            "name": {
                "type": "string",
                "description": "Who or what the row is about.",
            },
            "plan": {
                "type": "string",
                "description": "What approving will do, in a sentence or two.",
            },
        },
    })
}

/// What a card is, as a JSON schema. The guide on cards says what goes in it.
pub(crate) fn card_takes() -> Value {
    json!({
        "type": "object",
        "description": "What the row on Today says, written for a person who is not \
                        technical. It needs name and plan. The guide on cards lists the rest.",
        "properties": {
            "name": {
                "type": "string",
                "description": "Who or what the row is about.",
            },
            "plan": {
                "type": "string",
                "description": "What approving will do, in a sentence or two.",
            },
        },
        "required": ["name", "plan"],
    })
}

/// When something an AI prepares should run, with the request it is prepared in.
pub(crate) fn action_time(
    db: &Database,
    at: Option<&str>,
    turn: Option<i64>,
) -> Result<Option<ActionTime>, Said> {
    let at = at.map(|at| time_of(db, at)).transpose();
    let at = at.map_err(|why| Said::no(format!("Nothing was prepared. {why}")))?;
    Ok(at.map(|at| ActionTime { at, turn }))
}

/// Puts a change to the structure on Today, after trying it and any row changes that go
/// with it. The change is either the one tried under a number or the scripts given.
async fn propose_change(
    db: &Database,
    actor: &str,
    given: Value,
    tried: &TriedChanges,
    turn: Option<i64>,
) -> Said {
    let asked: ProposeChangeAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let title = asked.title.trim();
    if let Err(said) = written("The title", title, Some(MOST_TITLE)) {
        return said;
    }
    if asked.add_examples.is_some() && asked.replaces.is_none() {
        return Said::no(
            "add_examples goes with replaces, the row the new change takes the place of.",
        );
    }
    let old = match asked.replaces {
        Some(id) => match db.proposal(id).await {
            Ok(Some(old)) => {
                if old.status != ProposalStatus::Waiting {
                    return Said::no(format!(
                        "Row {id} is not waiting, so it cannot be replaced."
                    ));
                }
                if old.migration.is_none() {
                    return Said::no(format!(
                        "Row {id} does not stand for a structure change, so it cannot be \
                         replaced."
                    ));
                }
                Some(old)
            }
            Ok(None) => return Said::no(format!("There is no row with number {id}.")),
            Err(error) => return broke(error),
        },
        None => None,
    };
    let time = match action_time(db, asked.at.as_deref(), turn) {
        // What takes the place of a change for later is for later as well.
        Ok(None) => old
            .as_ref()
            .and_then(|old| old.at)
            .map(|at| ActionTime { at, turn }),
        Ok(time) => time,
        Err(said) => return said,
    };
    let number = asked.tried;
    let scripts_given = asked.up.is_some() || asked.down.is_some() || asked.rows.is_some();
    if number.is_some() && scripts_given {
        return Said::no("Give tried or the scripts, not both.");
    }
    let (up, down, kept_rows, kept_setup_rows) = match number {
        Some(number) => {
            let Some(found) = tried.get(number) else {
                return Said::no(format!(
                    "Nothing was prepared. Blank no longer has the change tried as {number}. \
                     Send up, down and rows again in propose_change."
                ));
            };
            (
                found.up.clone(),
                found.down.clone(),
                found.rows.clone(),
                found.setup_rows.clone(),
            )
        }
        None => {
            let (Some(up), Some(down)) = (asked.up, asked.down) else {
                return Said::no(
                    "Give tried, the number try_change answered with, or the up and down \
                     scripts.",
                );
            };
            if let Err(said) = scripts(&up, &down) {
                return said;
            }
            (up, down, None, None)
        }
    };
    let card = match &old {
        Some(old) => match replace_card(&old.card, &asked.card) {
            Ok(card) => card,
            Err(said) => return said,
        },
        None => match card_text(&asked.card) {
            Ok(card) => card,
            Err(said) => return said,
        },
    };
    let new_rows = match number {
        Some(_) => kept_rows,
        None => match optional_rows(asked.rows) {
            Ok(rows) => rows,
            Err(said) => return said,
        },
    };
    let given_examples = match asked.examples {
        Some(examples) => match tried.get(examples) {
            None => {
                return Said::no(format!(
                    "Nothing was prepared. Blank no longer has the change tried as {examples}. \
                     Try the examples again on the change's own number with try_change, and \
                     give that try's number as examples."
                ));
            }
            Some(found) => match found.rows.clone() {
                Some(rows) => Some(rows),
                None => {
                    return Said::no(format!(
                        "The change tried as {examples} carries no sample rows. Try sample rows \
                         with try_change on the change's own number and give that try's number \
                         as examples."
                    ));
                }
            },
        },
        None => None,
    };
    let add_examples = match optional_rows(asked.add_examples) {
        Ok(rows) => rows,
        Err(said) => return said,
    };
    let carried_examples = match (&old, &given_examples) {
        (Some(old), None) if old.examples != "[]" => {
            let tables = match db.org_tables_in_trial(up.clone()).await {
                Ok(Ok(tables)) => tables,
                Ok(Err(reason)) => return Said::no(format!("Nothing was prepared. {reason}")),
                Err(error) => return broke(error),
            };
            match keep_examples_of_tables(&old.examples, &tables) {
                Ok(examples) => examples,
                Err(said) => return said,
            }
        }
        (_, given) => given.clone(),
    };
    let examples = match append_changes(carried_examples.as_deref(), add_examples.as_deref()) {
        Ok(examples) => examples,
        Err(said) => return said,
    };
    let carried_rows = match &old {
        Some(old) => match kept_setup_rows {
            Some(rows) => Some(rows),
            None if old.changes != "[]" => Some(old.changes.clone()),
            None => None,
        },
        None => None,
    };
    let rows = match append_changes(carried_rows.as_deref(), new_rows.as_deref()) {
        Ok(rows) => rows,
        Err(said) => return said,
    };
    let proposed = db
        .propose_migration_with_rows_and_examples(
            actor,
            title,
            up,
            down,
            rows.clone(),
            examples.clone(),
        )
        .await;
    let change = match proposed {
        Ok(MigrationProposal::Recorded(change)) => change,
        Ok(MigrationProposal::Refused(trial)) => {
            if let Some(why) = &trial.examples_failure {
                return Said::no(format!(
                    "Nothing was prepared. The examples no longer fit the change: {why} Try \
                     them again on the change's own number with try_change, and give that \
                     try's number as examples."
                ));
            }
            let problem = trial
                .problem()
                .unwrap_or_else(|| "The change did not pass its trial.".to_string());
            return Said::no(format!(
                "Nothing was prepared. {}",
                refused_change(&problem, &trial)
            ));
        }
        Err(error) => return broke(error),
    };
    let added = db
        .add_rule_with_rows_and_examples(actor, change.id, card, rows, examples, time)
        .await;
    let added = match added {
        Ok(added) => added,
        Err(error) => {
            // Without a row on Today nobody could ever decide on the change.
            if let Err(error) = db.reject_migration(change.id, actor).await {
                tracing::warn!(doing = %error, "a change without a row could not be set aside");
            }
            return broke(error);
        }
    };
    if let Some(old) = old {
        match db.withdraw_proposal(old.id, actor).await {
            Ok(decided) => match decided.outcome {
                Outcome::Done => {}
                Outcome::Failed(reason) => {
                    withdraw_new_row(db, actor, added.id).await;
                    return Said::no(format!(
                        "Nothing was replaced. Row {} could not be taken off Today: {reason}",
                        old.id
                    ));
                }
            },
            Err(error) => {
                withdraw_new_row(db, actor, added.id).await;
                return broke(error);
            }
        }
    }
    if let Some(number) = number {
        tried.forget(number);
    }
    match time {
        Some(time) => Said::changed(waits_until(db, time.at)),
        None => Said::changed(
            "The change now waits on Today for a person's yes. Nothing changes until then.",
        ),
    }
}

/// Takes the new row of a failed replacement off Today again, and says in the log when that
/// itself fails.
async fn withdraw_new_row(db: &Database, actor: &str, id: i64) {
    if let Err(error) = db.withdraw_proposal(id, actor).await {
        tracing::warn!(
            doing = %format!("{error:#}"),
            "the replacement row could not be taken off Today again"
        );
    }
}

/// Checks a card and gives it as JSON text. A card is an object that says who or what the
/// row is about, and what approving does.
pub(crate) fn card_text(card: &Value) -> Result<String, Said> {
    let Some(fields) = card.as_object() else {
        return Err(Said::no(
            "The card must be a JSON object. The guide on cards says what goes in it.",
        ));
    };
    for needed in ["name", "plan"] {
        let there = fields
            .get(needed)
            .and_then(Value::as_str)
            .is_some_and(|text| !text.trim().is_empty());
        if !there {
            return Err(Said::no(format!(
                "The card needs \"{needed}\" as text. The guide on cards says what goes in it."
            )));
        }
    }
    if let Some(tour) = fields.get("tour")
        && let Err(said) = check_tour(tour)
    {
        return Err(said);
    }
    let text = card.to_string();
    written("The card", &text, Some(MOST_CARD))?;
    Ok(text)
}

/// Checks a card's tour, when it has one, and says what is wrong with it.
fn check_tour(tour: &Value) -> Result<(), Said> {
    let Some(steps) = tour.as_array() else {
        return Err(Said::no("The card's \"tour\" must be a list of steps."));
    };
    if steps.len() > MOST_TOUR_STEPS {
        return Err(Said::no(format!(
            "A tour has at most {MOST_TOUR_STEPS} steps. Pick the parts the person will use most."
        )));
    }
    let mut first_is_today = true;
    let mut today_after_first = false;
    for (at, step) in steps.iter().enumerate() {
        let Some(fields) = step.as_object() else {
            return Err(Said::no(
                "Each tour step needs \"title\" and \"words\" as text and one of \"today\": \
                 true, \"list\" or \"page\".",
            ));
        };
        let text = |key: &str| {
            fields
                .get(key)
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
        };
        let title = text("title");
        let words = text("words");
        let (place, today) = match (fields.get("today"), fields.get("list"), fields.get("page")) {
            (Some(Value::Bool(true)), None, None) => (true, true),
            (None, _, None) if text("list").is_some() => (true, false),
            (None, None, _) if text("page").is_some() => (true, false),
            _ => (false, false),
        };
        let (Some(title), Some(words), true) = (title, words, place) else {
            return Err(Said::no(
                "Each tour step needs \"title\" and \"words\" as text and one of \"today\": \
                 true, \"list\" or \"page\".",
            ));
        };
        if at == 0 {
            first_is_today = today;
        } else if today {
            today_after_first = true;
        }
        if title.chars().count() > MOST_TOUR_TITLE {
            return Err(Said::no(format!(
                "A tour step's \"title\" is at most {MOST_TOUR_TITLE} characters."
            )));
        }
        if words.chars().count() > MOST_TOUR_WORDS {
            return Err(Said::no(format!(
                "A tour step's \"words\" are at most {MOST_TOUR_WORDS} characters."
            )));
        }
    }
    if !steps.is_empty() && !first_is_today {
        return Err(Said::no(
            "A tour's first step is for Today: {\"today\": true, \"title\": \"...\", \"words\": \
             \"...\"}.",
        ));
    }
    if today_after_first {
        return Err(Said::no("Only a tour's first step is for Today."));
    }
    Ok(())
}

/// Fills in a replacement card from the old row's card: keys the new card gives win, and
/// the rest come from the old card.
fn replace_card(old: &str, card: &Value) -> Result<String, Said> {
    let Some(given) = card.as_object() else {
        return Err(Said::no(
            "The card must be a JSON object. The guide on cards says what goes in it.",
        ));
    };
    let old_fields: Value = serde_json::from_str(old)
        .map_err(|_| Said::no("The row on Today has a card Blank cannot read."))?;
    let Some(mut merged) = old_fields.as_object().cloned() else {
        return Err(Said::no("The row on Today has a card Blank cannot read."));
    };
    for (key, value) in given {
        merged.insert(key.clone(), value.clone());
    }
    card_text(&Value::Object(merged))
}

/// Adds the row changes in `extra` after the ones in `base`, as JSON text. `None` when
/// there are none in either.
fn append_changes(base: Option<&str>, extra: Option<&str>) -> Result<Option<String>, Said> {
    let mut all: Vec<Value> = Vec::new();
    for part in [base, extra].into_iter().flatten() {
        let parsed: Vec<Value> = serde_json::from_str(part)
            .map_err(|_| Said::no("The row changes could not be read."))?;
        all.extend(parsed);
    }
    if all.is_empty() {
        return Ok(None);
    }
    changes_text(all).map(Some)
}

/// Keeps only the example rows whose table exists once the change has run, as JSON text.
/// `None` when no example rows remain.
fn keep_examples_of_tables(examples: &str, tables: &[String]) -> Result<Option<String>, Said> {
    let parsed: Vec<Value> = serde_json::from_str(examples)
        .map_err(|_| Said::no("The example rows could not be read."))?;
    let kept: Vec<Value> = parsed
        .into_iter()
        .filter(|change| {
            change
                .get("table")
                .and_then(Value::as_str)
                .is_some_and(|table| tables.iter().any(|name| name == table))
        })
        .collect();
    if kept.is_empty() {
        return Ok(None);
    }
    changes_text(kept).map(Some)
}

/// What the `propose_rows` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeRowsAsked {
    card: Value,
    changes: Vec<Value>,
    #[serde(default)]
    at: Option<String>,
}

fn propose_rows_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "card": card_takes(),
            "at": at_takes(),
            "changes": {
                "type": "array",
                "minItems": 1,
                "maxItems": MOST_CHANGES,
                "description": "The row changes, applied in order. The guide on rows says \
                                how one is written.",
                "items": {
                    "type": "object",
                    "properties": {
                        "op": { "type": "string", "enum": ["insert", "update", "delete"] },
                        "table": {
                            "type": "string",
                            "description": "The table's name, without org.",
                        },
                        "row": {
                            "type": "object",
                            "description": "For an insert: the columns and their values.",
                        },
                        "key": {
                            "type": "object",
                            "description": "For an update or a delete: the row's primary key.",
                        },
                        "set": {
                            "type": "object",
                            "description": "For an update: the columns to change, with their \
                                            new values.",
                        },
                        "as": {
                            "type": "string",
                            "description": "A name for the row this change touches, for a \
                                            later change to refer to.",
                        },
                        "expect": {
                            "type": "object",
                            "description": "For an update or a delete: values the row must \
                                            still hold when the person approves.",
                        },
                    },
                    "required": ["op", "table"],
                },
            },
        },
        "required": ["card", "changes"],
        "additionalProperties": false,
    })
}

/// Puts row changes on Today as one row, after trying them.
async fn propose_rows(db: &Database, actor: &str, given: Value, turn: Option<i64>) -> Said {
    let asked: ProposeRowsAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let time = match action_time(db, asked.at.as_deref(), turn) {
        Ok(time) => time,
        Err(said) => return said,
    };
    let card = match card_text(&asked.card) {
        Ok(card) => card,
        Err(said) => return said,
    };
    let changes = match changes_text(asked.changes) {
        Ok(changes) => changes,
        Err(said) => return said,
    };
    match db.try_rows(changes.clone()).await {
        Ok(None) => {}
        Ok(Some(why)) => {
            return Said::no(format!(
                "These row changes would not work, so nothing was prepared: {why}"
            ));
        }
        Err(error) => return broke(error),
    }
    let proposal = NewProposal {
        card,
        changes,
        held: false,
        time,
        file: None,
    };
    match (db.add_proposal(actor, proposal).await, time) {
        (Ok(_), Some(time)) => Said::changed(waits_until(db, time.at)),
        (Ok(_), None) => Said::changed(
            "The row changes now wait on Today for a person's yes. Nothing changes until then.",
        ),
        (Err(error), _) => broke(error),
    }
}

/// What the `nothing` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NothingAsked {
    #[serde(default)]
    drop_waiting: bool,
}

fn nothing_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "drop_waiting": {
                "type": "boolean",
                "description": "Take away the suggestion that waits on this thread, because \
                                the newest email made it void.",
            },
        },
        "additionalProperties": false,
    })
}

/// Whether the reading's thread and person are still here.
async fn reading_present(db: &Database, reading: &ReadingPassInfo) -> bool {
    let Ok(Some(thread)) = db.mail_thread(&reading.person, reading.thread_id).await else {
        return false;
    };
    if thread.messages.is_empty() {
        return false;
    }
    if reading.person == "admin" {
        return true;
    }
    let Ok(people) = db.people().await else {
        return false;
    };
    people
        .iter()
        .any(|person| person.login == reading.person && person.state != PersonState::Left)
}

/// Puts the one suggestion for this thread on Today, for whoever holds every email and may
/// make all of its changes.
async fn suggest(
    db: &Database,
    actor: &str,
    given: Value,
    reading: Option<&ReadingPassInfo>,
) -> Said {
    let Some(reading) = reading else {
        return Said::no("The suggest tool is open only during a reading.");
    };
    let asked: ProposeRowsAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let time = match action_time(db, asked.at.as_deref(), None) {
        Ok(time) => time,
        Err(said) => return said,
    };
    let card = match card_text(&asked.card) {
        Ok(card) => card,
        Err(said) => return said,
    };
    let changes = match changes_text(asked.changes) {
        Ok(changes) => changes,
        Err(said) => return said,
    };
    if !reading_present(db, reading).await {
        reading.nothing_unless_suggested();
        return Said::no("The thread or the person is gone, so nothing was kept.");
    }
    let old = db
        .waiting_mail_suggestion_people(reading.fingerprints.clone())
        .await
        .unwrap_or_default();
    match db
        .add_mail_suggestion(
            actor,
            reading.fingerprints.clone(),
            card,
            changes,
            Vec::new(),
            time,
        )
        .await
    {
        Ok(MailSuggestionAdded::Added { id, people }) => {
            reading.suggested(id, people.into_iter().chain(old));
            Said::yes("The suggestion waits on Today for a person's approval. End the reading.")
        }
        Ok(MailSuggestionAdded::BadChanges(why)) => Said::no(format!(
            "These row changes would not work, so nothing was prepared: {why}"
        )),
        Ok(MailSuggestionAdded::Nobody) => {
            reading.nothing_unless_suggested();
            Said::no("Nobody who holds these emails may make these changes, so nothing was kept.")
        }
        Err(error) => broke(error),
    }
}

/// Says no change is needed, and takes away the suggestion that waits on the thread when
/// asked to because the newest email made it void.
async fn nothing(db: &Database, given: Value, reading: Option<&ReadingPassInfo>) -> Said {
    let Some(reading) = reading else {
        return Said::no("The nothing tool is open only during a reading.");
    };
    let asked: NothingAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let mut people = Vec::new();
    if asked.drop_waiting {
        people.extend(
            db.waiting_mail_suggestion_people(reading.fingerprints.clone())
                .await
                .unwrap_or_default(),
        );
        match db
            .drop_waiting_mail_suggestion(reading.fingerprints.clone())
            .await
        {
            Ok(dropped) => people.extend(dropped),
            Err(error) => return broke(error),
        }
    }
    reading.nothing(people);
    Said::yes("Nothing is suggested for this thread. End the reading.")
}

/// Checks the shape of a list of row changes and gives it as JSON text. What the changes
/// would do is for the engine to try.
fn changes_text(changes: Vec<Value>) -> Result<String, Said> {
    if changes.is_empty() {
        return Err(Said::no("There are no row changes to prepare."));
    }
    if changes.len() > MOST_CHANGES {
        return Err(Said::no(format!(
            "That is {} row changes. One proposal holds up to {MOST_CHANGES}.",
            changes.len()
        )));
    }
    for (at, change) in changes.iter().enumerate() {
        let Some(fields) = change.as_object() else {
            return Err(Said::no(format!(
                "Row change {} is not a JSON object.",
                at + 1
            )));
        };
        let unknown = fields
            .keys()
            .find(|key| !CHANGE_KEYS.contains(&key.as_str()));
        if let Some(key) = unknown {
            return Err(Said::no(format!(
                "Row change {} has \"{key}\", which a row change cannot have. It can have {}.",
                at + 1,
                CHANGE_KEYS.join(", ")
            )));
        }
        let table = fields
            .get("table")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if table.trim_start().starts_with("whatsapp.") {
            return Err(Said::no(blank_db::WHATSAPP_BY_HAND));
        }
    }
    let text = Value::Array(changes).to_string();
    written("The row changes", &text, None)?;
    Ok(text)
}

/// What the `fact` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FactAsked {
    kind: String,
    data: Value,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    quote: Option<Value>,
}

fn fact_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {
                "type": "string",
                "description": "The kind of fact, as the map names it: payment_received.",
            },
            "data": {
                "type": "object",
                "description": "The values the workspace's rule reads. Read the rule to see \
                                which.",
            },
            "source": {
                "type": "string",
                "description": "Where this came from, in words a person reads: You typed.",
            },
            "quote": {
                "description": "The exact words it was read from: one text, or a list of \
                                pieces like {\"text\": \"paid 1041\", \"marked\": true}, where \
                                marked says a value was read from those words.",
            },
        },
        "required": ["kind", "data"],
        "additionalProperties": false,
    })
}

/// Records a fact, and has the workspace's rule for its kind prepare what follows.
async fn fact(db: &Database, actor: &str, given: Value) -> Said {
    let asked: FactAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let kind = asked.kind.trim();
    if !is_kind(kind) {
        return Said::no(
            "A kind is lowercase letters, digits and underscores, starts with a letter and \
             has at most 48 characters: payment_received.",
        );
    }
    if !asked.data.is_object() {
        return Said::no("The data must be a JSON object with the values the rule reads.");
    }
    let data = asked.data.to_string();
    if let Err(said) = written("The data", &data, None) {
        return said;
    }
    let source = asked.source.unwrap_or_default().trim().to_string();
    if source.len() > MOST_TITLE || source.contains('\0') {
        return Said::no(format!(
            "The source must be a few plain words, up to {MOST_TITLE} bytes."
        ));
    }
    let quote = match quote_text(asked.quote) {
        Ok(quote) => quote,
        Err(said) => return said,
    };
    // A fact of a kind without a rule would be kept and never acted on.
    match db.handles_fact(kind).await {
        Ok(true) => {}
        Ok(false) => return no_rule(kind),
        Err(error) => return broke(error),
    }
    let new = NewFact {
        kind: kind.to_string(),
        data,
        source,
        quote,
    };
    let recorded = match db.record_fact(actor, new).await {
        Ok(recorded) => recorded,
        Err(error) => return broke(error),
    };
    match db.handle_fact(recorded.id, actor).await {
        Ok(FactOutcome::Prepared(rows)) if rows.is_empty() => {
            Said::yes("The fact is recorded. The workspace's rule prepared nothing for it.")
        }
        Ok(FactOutcome::Prepared(rows)) => Said::changed(format!(
            "The fact is recorded, and the workspace's rule prepared {} on Today.",
            counted(rows.len(), "row")
        )),
        Ok(FactOutcome::NoHandler) => no_rule(kind),
        Ok(FactOutcome::Failed(why)) => Said::no(format!(
            "The workspace's rule for {kind} failed, so nothing was prepared: {why}"
        )),
        Err(error) => broke(error),
    }
}

/// Whether a text can be the kind of a fact: `payment_received`.
fn is_kind(kind: &str) -> bool {
    let mut letters = kind.chars();
    kind.len() <= 48
        && letters
            .next()
            .is_some_and(|first| first.is_ascii_lowercase())
        && letters.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// What the `fact` tool says about a kind the workspace has no rule for.
fn no_rule(kind: &str) -> Said {
    Said::no(format!(
        "The workspace has no rule for facts of kind {kind}, so nothing was prepared. The map \
         lists the kinds it handles. Without a rule, prepare the rows with propose_rows."
    ))
}

/// The words a fact was read from, as the JSON text of a list of pieces. One text becomes
/// one piece that marks nothing.
fn quote_text(quote: Option<Value>) -> Result<String, Said> {
    let pieces = match quote {
        None | Some(Value::Null) => json!([]),
        Some(Value::String(text)) if text.trim().is_empty() => json!([]),
        Some(Value::String(text)) => json!([{ "text": text, "marked": false }]),
        Some(Value::Array(pieces)) => Value::Array(pieces),
        Some(_) => {
            return Err(Said::no(
                "The quote must be text, or a list of pieces like {\"text\": \"...\", \
                 \"marked\": true}.",
            ));
        }
    };
    let text = pieces.to_string();
    written("The quote", &text, Some(MOST_CARD))?;
    Ok(text)
}

/// What the `look` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LookAsked {
    #[serde(default)]
    list: Option<String>,
    #[serde(default)]
    form: Option<bool>,
    #[serde(default, rename = "as")]
    as_view: Option<String>,
    #[serde(default)]
    month: Option<String>,
    #[serde(default)]
    week: Option<String>,
    #[serde(default)]
    sheet: Option<SheetRef>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    today: Option<bool>,
    #[serde(default)]
    tried: Option<i64>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
}

fn look_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "list": {
                "type": "string",
                "description": "The id of a list, as the map names it.",
            },
            "form": {
                "type": "boolean",
                "description": "With list: show the list with its new-row form open.",
            },
            "as": {
                "type": "string",
                "enum": ["board", "calendar", "timeline"],
                "description": "With list: show the list as its board, its calendar or its timeline, when it has one.",
            },
            "month": {
                "type": "string",
                "description": "With as set to calendar or timeline: the month to show. Left out, this month for a calendar, and for a timeline the days around today.",
            },
            "week": {
                "type": "string",
                "description": "With as set to calendar: any day of a week, to show that week with its hours in place of a month.",
            },
            "sheet": {
                "type": "object",
                "description": "A sheet (a record): its kind and key.",
                "properties": {
                    "kind": { "type": "string", "description": "The sheet's kind, as the workspace names it." },
                    "key": { "type": "string", "description": "Which one." },
                },
                "required": ["kind", "key"],
                "additionalProperties": false,
            },
            "page": {
                "type": "string",
                "description": "The id of a page, as the map names it.",
            },
            "today": {
                "type": "boolean",
                "description": "Set it to true to show Today.",
            },
            "tried": {
                "type": "integer",
                "minimum": 1,
                "description": "The number try_change answered with. The picture shows the screen as it would be after that change, and nothing is kept.",
            },
            "width": {
                "type": "integer",
                "minimum": 1,
                "description": "The picture's width in points. Give it with height. Left out, the person's own window width.",
            },
            "height": {
                "type": "integer",
                "minimum": 1,
                "description": "The picture's height in points. Give it with width. Left out, the person's own window height.",
            },
        },
        "additionalProperties": false,
    })
}

/// Whether `text` is a real day written `YYYY-MM-DD`.
fn is_day(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if bytes
        .iter()
        .enumerate()
        .any(|(at, byte)| at != 4 && at != 7 && !byte.is_ascii_digit())
    {
        return false;
    }
    let year = text[0..4].parse::<u32>().unwrap_or(0);
    let month = text[5..7].parse::<u32>().unwrap_or(0);
    let day = text[8..10].parse::<u32>().unwrap_or(0);
    if year == 0 || !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    day <= days
}

/// Whether `text` is a month written `YYYY-MM`.
fn is_month(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return false;
    }
    if bytes
        .iter()
        .enumerate()
        .any(|(at, byte)| at != 4 && !byte.is_ascii_digit())
    {
        return false;
    }
    let year = text[0..4].parse::<u32>().ok().unwrap_or(0);
    let month = text[5..7].parse::<u32>().ok().unwrap_or(0);
    year >= 1 && (1..=12).contains(&month)
}

/// Shows the AI a picture of one screen, or why there is no picture.
async fn look(db: &Database, given: Value, person: &Person) -> Said {
    let tried = person.tried();
    let asked: LookAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let list = asked
        .list
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let page = asked
        .page
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let today = asked.today.unwrap_or(false);
    let sheet = match &asked.sheet {
        Some(sheet) => {
            let kind = sheet.kind.trim();
            let key = sheet.key.trim();
            if kind.is_empty() || key.is_empty() {
                return Said::no("A sheet needs both its kind and its key.");
            }
            Some((kind, key))
        }
        None => None,
    };
    if asked.as_view.is_some() && list.is_none() {
        return Said::no("The as key goes with list, the id of a list.");
    }
    let named = u8::from(list.is_some())
        + u8::from(page.is_some())
        + u8::from(sheet.is_some())
        + u8::from(today);
    if named == 0 {
        return Said::no(
            "Say what to look at: today, a list, a sheet with kind and key, or a page.",
        );
    }
    if named > 1 {
        return Said::no("Look at one screen at a time: today, a list, a sheet or a page.");
    }
    if asked.form.is_some() && list.is_none() {
        return Said::no("The form key goes with list, the id of a list.");
    }
    let as_view = match asked.as_view.as_deref() {
        None => None,
        Some("board") => Some(ListViewKind::Board),
        Some("calendar") => Some(ListViewKind::Calendar),
        Some("timeline") => Some(ListViewKind::Timeline),
        Some(_) => return Said::no("The as key takes \"board\", \"calendar\" or \"timeline\"."),
    };
    if asked.month.is_some()
        && !matches!(
            as_view,
            Some(ListViewKind::Calendar | ListViewKind::Timeline)
        )
    {
        return Said::no("The month key goes with as set to calendar or timeline.");
    }
    if asked.week.is_some() && as_view != Some(ListViewKind::Calendar) {
        return Said::no("The week key goes with as set to calendar.");
    }
    if asked.week.is_some() && asked.month.is_some() {
        return Said::no("Give a month or a week, not both.");
    }
    let month = match asked.month.as_deref() {
        Some(month) if is_month(month) => Some(month.to_string()),
        Some(_) => return Said::no("Write the month as YYYY-MM, such as 2027-01."),
        None => None,
    };
    let week = match asked.week.as_deref() {
        Some(week) if is_day(week) => Some(week.to_string()),
        Some(_) => {
            return Said::no("Write the week as a day in it, YYYY-MM-DD, such as 2027-01-05.");
        }
        None => None,
    };
    let size = match (asked.width, asked.height) {
        (None, None) => None,
        (Some(width), Some(height)) if width > 0 && height > 0 => Some(LookSize { width, height }),
        (Some(_), Some(_)) => {
            return Said::no("The picture size must be wider and taller than zero points.");
        }
        _ => return Said::no("Give both width and height, or neither."),
    };
    let (screen, at) = match (list, page, sheet) {
        (Some(list), _, _) => (
            Screen::List {
                list: list.to_string(),
                view: as_view,
                month: month.clone(),
                week: week.clone(),
            },
            LookAt::List {
                list: list.to_string(),
                form: asked.form.unwrap_or(false),
                view: as_view,
                month,
                week,
            },
        ),
        (_, Some(page), _) => (
            Screen::Page {
                page: page.to_string(),
            },
            LookAt::Page {
                page: page.to_string(),
            },
        ),
        (_, _, Some((kind, key))) => (
            Screen::Sheet {
                kind: kind.to_string(),
                key: key.to_string(),
            },
            LookAt::Sheet {
                kind: kind.to_string(),
                key: key.to_string(),
            },
        ),
        _ => (Screen::Today, LookAt::Today),
    };
    let loaded = match asked.tried {
        Some(number) => {
            let Some(kept) = tried.get(number) else {
                return Said::no(format!(
                    "Blank no longer keeps the change tried as {number}, so there is no picture."
                ));
            };
            db.screen_in_trial(kept.up.clone(), kept.rows_for_preview(), screen)
                .await
        }
        None => db.screen(screen).await,
    };
    let loaded = match loaded {
        Ok(Ok(loaded)) => loaded,
        Ok(Err(problem)) => return Said::no(problem.sentence()),
        Err(error) => return broke(error),
    };
    let content = LookContent {
        workspace: LookWorkspace {
            lists: loaded.workspace.lists,
            pages: loaded.workspace.pages,
            day: loaded.workspace.day,
            date: loaded.workspace.date,
        },
        view: match loaded.view {
            ScreenView::Today(items) => LookView::Today { items },
            ScreenView::List {
                summary,
                page,
                board,
                calendar,
                timeline,
            } => LookView::List {
                summary,
                page,
                board,
                calendar,
                timeline,
            },
            ScreenView::Sheet { sheet, history } => LookView::Sheet { sheet, history },
            ScreenView::Page(page) => LookView::Page { page },
        },
    };
    let shows = picture_shows(&at, &content);
    match person.ask_picture(at, content, size).await {
        Ok(answer) => match (answer.png, answer.reason) {
            (Some(png), _) => {
                let text = match answer.size.or(size) {
                    Some(shown) => {
                        format!("{shows} at {} × {} points.", shown.width, shown.height)
                    }
                    None => format!("{shows}."),
                };
                Said::pictured(text, png)
            }
            (None, Some(reason)) if !reason.trim().is_empty() => Said::no(reason),
            (None, _) => Said::no("No window of Blank gave a picture."),
        },
        Err(reason) => Said::no(reason),
    }
}

/// What a picture shows, as the start of its one line of text.
fn picture_shows(screen: &LookAt, content: &LookContent) -> String {
    let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    match screen {
        LookAt::List { list, form, .. } => {
            let name = match &content.view {
                LookView::List { summary, .. } => summary.name.clone(),
                _ => list.clone(),
            };
            if *form {
                format!(
                    "The picture shows the list \"{}\" with its new-row form open",
                    flat(&name)
                )
            } else {
                format!("The picture shows the list \"{}\"", flat(&name))
            }
        }
        LookAt::Sheet { kind, key } => {
            let title = match &content.view {
                LookView::Sheet { sheet, .. } => sheet.title.trim().to_string(),
                _ => String::new(),
            };
            if title.is_empty() {
                format!("The picture shows the {} sheet {}", flat(kind), flat(key))
            } else {
                format!(
                    "The picture shows the {} sheet \"{}\"",
                    flat(kind),
                    flat(&title)
                )
            }
        }
        LookAt::Page { page } => {
            let name = content
                .workspace
                .pages
                .iter()
                .find(|known| &known.id == page)
                .map(|known| known.name.clone())
                .unwrap_or_else(|| page.clone());
            format!("The picture shows the page \"{}\"", flat(&name))
        }
        LookAt::Today => "The picture shows Today".to_string(),
    }
}

/// A count with its noun: `1 row`, `3 rows`.
fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// What file_tools says about a kind of file Blank has no editor for.
const UNKNOWN_KIND: &str = "Blank has editors for three kinds of file: sheet, word and pdf.";

/// A row whose file field the AI names, so Blank can check it and name the file's path.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RowAsked {
    sheet: String,
    key: String,
    value: String,
}

/// The optional `rows` argument of the two file tools.
fn file_rows_takes() -> Value {
    json!({
        "type": "array",
        "description": "Rows whose file fields you need, each with the sheet's kind, the \
                        row's key and the file field's value. Blank looks each up as the \
                        person and names its full path.",
        "items": {
            "type": "object",
            "properties": {
                "sheet": {
                    "type": "string",
                    "description": "The sheet's kind, as the workspace names it.",
                },
                "key": {
                    "type": "string",
                    "description": "The row's key.",
                },
                "value": {
                    "type": "string",
                    "description": "The file field's value, such as \
                                    k3f9x2abq7wz/Quote.pdf.",
                },
            },
            "required": ["sheet", "key", "value"],
            "additionalProperties": false,
        },
    })
}

/// What the `file_tools` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileToolsAsked {
    kind: String,
    #[serde(default)]
    rows: Vec<RowAsked>,
}

fn file_tools_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {
                "type": "string",
                "enum": ["sheet", "word", "pdf"],
                "description": "The kind of file: sheet for Excel, word for Word, pdf for PDF.",
            },
            "rows": file_rows_takes(),
        },
        "required": ["kind"],
        "additionalProperties": false,
    })
}

/// Lists the editor's tools for one kind of file, and the folders the AI may use.
async fn file_tools(
    db: &Database,
    given: Value,
    shared: &Shared,
    turn: Option<i64>,
    admin: bool,
) -> Said {
    let asked: FileToolsAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let kind = match kind_of(&asked.kind) {
        Ok(kind) => kind,
        Err(said) => return said,
    };
    let Some(state) = turn.and_then(|id| shared.file_turn(id)) else {
        return Said::no(editor_stopped(kind));
    };
    let rows: Vec<(String, String, String)> = asked
        .rows
        .into_iter()
        .map(|row| (row.sheet, row.key, row.value))
        .collect();
    state.prepare(db, admin).await;
    let paths = if rows.is_empty() {
        Vec::new()
    } else {
        match state.row_paths(db, admin, &rows).await {
            Some(paths) => paths,
            None => return Said::no("There is no such file on that row."),
        }
    };
    let paths: Vec<String> = paths
        .into_iter()
        .map(|path| path.display().to_string())
        .collect();
    let listing = tokio::task::spawn_blocking(move || {
        let tools = state.list_tools(kind)?;
        let folders: Vec<String> = state
            .folders()
            .iter()
            .map(|folder| folder.display().to_string())
            .collect();
        let fresh = state.fresh().map(|folder| folder.display().to_string());
        let mut answer = json!({
            "folders": folders,
            "new": fresh,
            "paths": paths,
            "tools": tools,
        });
        let copies: Vec<String> = state.copies().into_iter().map(|(_, told)| told).collect();
        if !copies.is_empty() {
            answer["copies"] = json!(copies);
        }
        Ok::<_, FileError>(answer)
    })
    .await;
    match listing {
        Ok(Ok(answer)) => Said::yes(answer.to_string()),
        Ok(Err(error)) => Said::no(editor_failed(kind, error)),
        Err(error) => {
            tracing::warn!(%error, "the file tools could not be listed");
            Said::no(editor_stopped(kind))
        }
    }
}

/// What the `file_tool` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileToolAsked {
    kind: String,
    tool: String,
    #[serde(default)]
    arguments: Value,
    #[serde(default)]
    rows: Vec<RowAsked>,
}

fn file_tool_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {
                "type": "string",
                "enum": ["sheet", "word", "pdf"],
                "description": "The kind of file: sheet for Excel, word for Word, pdf for PDF.",
            },
            "tool": {
                "type": "string",
                "description": "The tool's name, as file_tools gave it.",
            },
            "arguments": {
                "type": "object",
                "description": "The arguments the tool takes, as file_tools described them. Use {} when it takes none.",
            },
            "rows": file_rows_takes(),
        },
        "required": ["kind", "tool", "arguments"],
        "additionalProperties": false,
    })
}

/// Runs one tool of the editor for a kind of file and gives what it said.
async fn file_tool(
    db: &Database,
    given: Value,
    shared: &Shared,
    turn: Option<i64>,
    admin: bool,
) -> Said {
    let asked: FileToolAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let FileToolAsked {
        kind: kind_key,
        tool,
        arguments,
        rows,
    } = asked;
    let kind = match kind_of(&kind_key) {
        Ok(kind) => kind,
        Err(said) => return said,
    };
    let Some(state) = turn.and_then(|id| shared.file_turn(id)) else {
        return Said::no(editor_stopped(kind));
    };
    let rows: Vec<(String, String, String)> = rows
        .into_iter()
        .map(|row| (row.sheet, row.key, row.value))
        .collect();
    state.prepare(db, admin).await;
    let paths = if rows.is_empty() {
        Vec::new()
    } else {
        match state.row_paths(db, admin, &rows).await {
            Some(paths) => paths,
            None => return Said::no("There is no such file on that row."),
        }
    };
    let copies = state.copies().into_iter();
    let copies = copies.filter(|(copy, _)| paths.contains(copy));
    let told: Vec<String> = copies.map(|(_, told)| told).collect();
    let paths = paths.iter().map(|path| path.display().to_string());
    let paths: Vec<String> = paths.chain(told).collect();
    let answer = tokio::task::spawn_blocking(move || state.call_tool(kind, &tool, arguments)).await;
    match answer {
        Ok(Ok(answer)) => {
            let mut text = answer.text;
            if !paths.is_empty() {
                let mut named = paths.join("\n");
                if !text.is_empty() {
                    named.push('\n');
                    named.push_str(&text);
                }
                text = named;
            }
            Said::yes(text)
        }
        Ok(Err(error)) => Said::no(editor_failed(kind, error)),
        Err(error) => {
            tracing::warn!(%error, "a file tool could not be called");
            Said::no(editor_stopped(kind))
        }
    }
}

/// The kind for a key a file tool was given, or what to say about one Blank has no editor for.
pub(crate) fn kind_of(key: &str) -> Result<FileKind, Said> {
    FileKind::from_key(key.trim()).ok_or_else(|| Said::no(UNKNOWN_KIND))
}

/// What the AI is told when an editor could not list or call its tools.
pub(crate) fn editor_failed(kind: FileKind, error: FileError) -> String {
    match error {
        FileError::Download => format!(
            "The editor for {} files could not be downloaded. Check the internet connection \
             and ask again.",
            kind.label()
        ),
        FileError::NoEditor => {
            format!(
                "There is no editor for {} files for this computer yet.",
                kind.label()
            )
        }
        FileError::Stopped => editor_stopped(kind),
        FileError::TimedOut => "The editor did not answer in time.".to_string(),
    }
}

/// What the AI is told when an editor program did not start or stopped.
fn editor_stopped(kind: FileKind) -> String {
    format!(
        "The editor for {} files stopped. Nothing after the last save is in the file.",
        kind.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_tour_is_refused_with_plain_words() {
        let refused = |card: Value| {
            let said = card_text(&card).unwrap_err();
            assert!(said.refused);
            said.text
        };
        let card = |tour: Value| json!({"name": "A", "plan": "B", "tour": tour});
        let step =
            |title: &str, words: &str| json!({"list": "jobs", "title": title, "words": words});

        assert_eq!(
            refused(card(json!("jobs"))),
            "The card's \"tour\" must be a list of steps."
        );
        assert_eq!(
            refused(card(Value::Array(vec![step("T", "W"); 6]))),
            "A tour has at most 5 steps. Pick the parts the person will use most."
        );
        let wrong = "Each tour step needs \"title\" and \"words\" as text and one of \"today\": \
                     true, \"list\" or \"page\".";
        assert_eq!(
            refused(card(json!([{"list": "jobs", "title": "Jobs"}]))),
            wrong
        );
        assert_eq!(
            refused(card(json!([{"title": "Jobs", "words": "W"}]))),
            wrong
        );
        assert_eq!(
            refused(card(json!([
                {"list": "jobs", "page": "overview", "title": "Jobs", "words": "W"}
            ]))),
            wrong
        );
        assert_eq!(
            refused(card(json!([{"list": "jobs", "title": "Jobs", "words": 3}]))),
            wrong
        );
        assert_eq!(
            refused(card(
                json!([{"today": false, "title": "Today", "words": "W"}])
            )),
            wrong
        );
        assert_eq!(
            refused(card(
                json!([{"today": true, "list": "jobs", "title": "Today", "words": "W"}])
            )),
            wrong
        );
        assert_eq!(
            refused(card(
                json!([{"list": "jobs", "title": "Jobs", "words": "W"}])
            )),
            "A tour's first step is for Today: {\"today\": true, \"title\": \"...\", \"words\": \
             \"...\"}."
        );
        assert_eq!(
            refused(card(json!([
                {"today": true, "title": "Today", "words": "W"},
                {"list": "jobs", "title": "Jobs", "words": "W"},
                {"today": true, "title": "Again", "words": "W"}
            ]))),
            "Only a tour's first step is for Today."
        );
        assert_eq!(
            refused(card(json!([{
                "list": "jobs",
                "title": "é".repeat(41),
                "words": "W"
            }]))),
            "A tour step's \"title\" is at most 40 characters."
        );
        assert_eq!(
            refused(card(json!([{
                "list": "jobs",
                "title": "Jobs",
                "words": "é".repeat(161)
            }]))),
            "A tour step's \"words\" are at most 160 characters."
        );

        assert!(card_text(&card(json!([]))).is_ok());
        assert!(
            card_text(&card(json!([
                {"today": true, "title": "Today", "words": "Approve what waits."},
                {"list": "jobs", "title": "é".repeat(40), "words": "é".repeat(160)}
            ])))
            .is_ok()
        );
        assert!(
            card_text(&card(
                json!([{"today": true, "title": "Today", "words": "Approve what waits."}])
            ))
            .is_ok()
        );
        assert!(card_text(&json!({"name": "A", "plan": "B"})).is_ok());
    }

    #[test]
    fn a_replaced_setup_keeps_the_parts_of_the_card_that_were_not_given() {
        let old = json!({
            "name": "Your workspace",
            "plan": "Builds your lists.",
            "tour": [{"today": true, "title": "Today", "words": "What waits."}],
            "proof": {"lines": ["Customers and jobs"]},
        });
        let merged = match replace_card(
            &old.to_string(),
            &json!({"plan": "Builds your lists and pages."}),
        ) {
            Ok(card) => card,
            Err(said) => panic!("{}", said.text),
        };
        let fields: Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(fields["name"], "Your workspace");
        assert_eq!(fields["plan"], "Builds your lists and pages.");
        assert_eq!(fields["tour"], old["tour"]);
        assert_eq!(fields["proof"], old["proof"]);
    }
}
