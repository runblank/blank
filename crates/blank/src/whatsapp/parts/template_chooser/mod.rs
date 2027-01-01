//! The chooser of templates: a dialog with a search, filters and pages, the values of the
//! template that is chosen, and how it will look on a phone.

mod slots;
mod source;

pub use slots::{greet, missing_values, template_slots, template_with};
pub use source::{Reading, TemplateSource};
