//! Where a chooser reads the templates from.

use anyhow::Result;
use blank_protocol::{
    Values,
    whatsapp::{ListOf, TemplateFound, TemplateOf, TemplatePage, ValuesOf},
};
use gpui::{App, Task};

/// What is being read. `None` while nothing can be read, such as without a workspace.
pub type Reading<T> = Option<Task<Result<T>>>;

/// A place to read templates from.
pub trait TemplateSource {
    /// A part of the list.
    fn templates(&self, asked: ListOf, cx: &App) -> Reading<TemplatePage>;
    /// One template as a whole.
    fn template(&self, asked: TemplateOf, cx: &App) -> Reading<Option<TemplateFound>>;
    /// The values one column of the list holds, for its filter.
    fn values(&self, asked: ValuesOf, cx: &App) -> Reading<Values>;
}
