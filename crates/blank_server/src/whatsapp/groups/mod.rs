//! Groups: what Meta tells about them, and what a person or an agent does with them.

use std::sync::Arc;

use blank_protocol::whatsapp::Part;

use super::news;
use crate::shared::Shared;

mod came;

pub(super) use came::came;

/// Says that a group changed, to everybody who sees it.
fn told(shared: &Arc<Shared>, group: &str) {
    let parts = [Part::Groups, Part::Chats, Part::Messages];
    news::changed(shared, &parts, Some(group));
}
