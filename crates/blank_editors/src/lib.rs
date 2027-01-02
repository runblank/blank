//! Blank's editors for Excel, Word and PDF files: getting one onto this computer, starting it, and talking to it.

pub mod fetch;

pub mod new_file;

pub use fetch::{
    EditorOffer, FetchOutcome, available_editor, check_for_update, current_target, get, installed,
    list_address, offers_from_list,
};

pub mod session;

pub use session::{Ending, Event, Events, OpenOptions, Recv, Refusal, Session};

pub mod tools;

pub mod whole;

pub use blank_editor_wire::FileKind;
