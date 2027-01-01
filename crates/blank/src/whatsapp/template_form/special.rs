//! The special kinds of template. What only one of them has belongs here: which of them the
//! form can fill in, and their fields.

use blank_whatsapp::{Category, TemplateKind, rules::template::kinds_of};
use gpui::{Context, Div, Window};

use super::TemplateForm;

/// Whether the form has all the fields of this kind.
fn is_ready(kind: &TemplateKind) -> bool {
    matches!(kind, TemplateKind::Default | TemplateKind::CopyCode)
}

/// The kinds that can be chosen in this category, the usual one first.
pub fn kinds(category: Category) -> Vec<TemplateKind> {
    let mut kinds = kinds_of(category);
    kinds.retain(is_ready);
    kinds
}

impl TemplateForm {
    /// The sections under the others with the fields that only one kind has. What is wrong in
    /// them has a name that begins with `kind.`.
    pub(super) fn special(&mut self, _: &mut Window, _: &mut Context<Self>) -> Vec<Div> {
        Vec::new()
    }
}
