//! The special kinds of template at Meta: cards, offers that end, bookings, products, orders to
//! pay, and login codes that an app takes by itself. Everything that is different for them
//! belongs here. Blank can't submit one of these yet.

use serde_json::Value;

use crate::{Template, TemplateKind};

/// Whether a template of this kind has nothing but the ordinary parts.
pub(super) fn is_ordinary(kind: &TemplateKind) -> bool {
    matches!(kind, TemplateKind::Default | TemplateKind::CopyCode)
}

/// The parts of a special kind as Meta reads them.
pub(super) fn for_meta(_template: &Template) -> Option<Vec<Value>> {
    None
}
