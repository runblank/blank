//! The draft of a template. It is kept by itself while somebody writes, and read again when
//! somebody else changed it, such as an AI that fills it in.

use std::{collections::BTreeMap, time::Duration};

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{ByName, ListOf, MOST_ROWS, TemplateFound, TemplateOf, TemplateState},
};
use blank_whatsapp::{
    ButtonKind, Category, Refusal, SaveTemplate, SavedTemplate, Template,
    rules::template::LONGEST_NAME,
};
use gpui::{App, Context, Entity, Task};

use super::{
    TemplateForm,
    asking::{ask, ask_until_it_comes},
    kind_words::OF_KIND,
    merge::merge,
};
use crate::{
    store::Store,
    whatsapp::{TemplateKey, TemplateStart, leaving::keep_trying},
};

/// How long after the last change a draft is kept.
const PAUSE: Duration = Duration::from_millis(700);

/// How long after it couldn't be kept it is tried again.
const AGAIN: Duration = Duration::from_secs(5);

/// What a template is called that nobody gave a name, by the rules for its name.
pub const NO_NAME: &str = "no_name";
/// How many numbers are tried behind a name that others have.
const MOST_NUMBERS: u32 = 50;

/// The template as the workspace has it.
pub struct Draft {
    /// Its name and language there. `None` while it isn't there.
    pub key: Option<TemplateKey>,
    pub kept: Template,
    /// Meta has it. `None` until it was read.
    pub at_meta: Option<bool>,
    /// Somebody changed something in the form, and it didn't go to Meta or away since.
    pub touched: bool,
    /// The wait before it is kept.
    pause: Option<Task<()>>,
    /// Being kept. Gives the name it was kept under.
    keeping: Option<Task<Option<TemplateKey>>>,
    /// It was changed while it was being kept.
    again: bool,
    /// What was found wrong there the last time it was kept.
    found_wrong: Vec<Refusal>,
    /// A name that another template has.
    taken: Option<TemplateKey>,
    /// When the newest draft was written that stood there before the form was opened.
    before: Option<i64>,
    /// It couldn't be kept the last time.
    pub failed: bool,
}

impl Draft {
    /// A draft that is nowhere yet.
    pub fn new(kept: Template) -> Self {
        Self {
            key: None,
            kept,
            at_meta: None,
            touched: false,
            pause: None,
            keeping: None,
            again: false,
            found_wrong: Vec::new(),
            taken: None,
            before: None,
            failed: false,
        }
    }

    /// The workspace has `kept` now, and found `wrong` in it.
    pub fn saved(&mut self, key: TemplateKey, kept: Template, wrong: Vec<Refusal>) {
        self.key = Some(key);
        self.kept = kept;
        self.found_wrong = wrong;
    }

    /// Keeps nothing more by itself. Gives what is being kept right now.
    pub fn hold(&mut self) -> Option<Task<Option<TemplateKey>>> {
        self.pause = None;
        self.again = false;
        self.keeping.take()
    }

    /// Whether another template has the name and the language of this one.
    pub fn is_taken(&self, template: &Template) -> bool {
        self.taken.as_ref() == Some(&key_of(template))
    }

    /// What only the workspace could know about `template`: that its name isn't free, or that
    /// another one says the same.
    pub fn found_wrong(&self, template: &Template) -> impl Iterator<Item = &Refusal> {
        let kept = &self.kept;
        let same_name = key_of(kept) == key_of(template);
        let same_words = (&kept.body, &kept.footer) == (&template.body, &template.footer);
        let found = self.found_wrong.iter();
        found.filter(move |refusal| match refusal.at.as_deref() {
            Some("name") => same_name,
            Some("body") => same_name && same_words,
            _ => false,
        })
    }
}

/// What came of keeping a draft.
enum Kept {
    Saved(Box<SavedTemplate>),
    /// Another template is called that.
    Taken,
    Failed,
}

/// What a template is known by.
pub fn key_of(template: &Template) -> TemplateKey {
    TemplateKey {
        name: template.name.clone(),
        language: template.language.clone(),
    }
}

fn template_of(key: &TemplateKey) -> TemplateOf {
    TemplateOf {
        name: key.name.clone(),
        language: key.language.clone(),
    }
}

/// The name for a template made from the ready one called `ready`: without its number.
pub fn own_name(ready: &str) -> &str {
    let name = ready.strip_suffix("_form").unwrap_or(ready);
    match name.rsplit_once('_') {
        Some((own, number)) if number.bytes().all(|byte| byte.is_ascii_digit()) => own,
        _ => ready,
    }
}

/// The templates of this name, in every language.
pub fn named(name: &str) -> ListOf {
    only("name", name, MOST_ROWS)
}

/// The first templates with this value in a column of their list.
fn only(column: &str, value: &str, count: u64) -> ListOf {
    let filter = Filter {
        column: column.to_string(),
        keep: vec![value.to_string()],
        from: None,
        to: None,
    };
    ListOf {
        find: ListQuery {
            filters: vec![filter],
            ..ListQuery::default()
        },
        from: 0,
        count,
    }
}

impl TemplateForm {
    /// Reads what the form begins with.
    pub(super) fn begin(&mut self, start: &TemplateStart, cx: &mut Context<Self>) {
        match start {
            TemplateStart::New => self.look_for_written(cx),
            TemplateStart::Edit(key) => {
                // An empty form would be taken for an empty template.
                let (asked, key) = (template_of(key), key.clone());
                ask_until_it_comes::<call::WhatsAppTemplate, _>(
                    &self.frame,
                    asked,
                    cx,
                    |this, found, cx| {
                        if this.draft.key.is_none() {
                            this.take_found(key, found, cx);
                        }
                    },
                );
            }
            TemplateStart::Copy(key) => {
                let asked = template_of(key);
                ask::<call::WhatsAppTemplate, _>(&self.frame, asked, cx, |this, found, cx| {
                    if let Some(found) = found {
                        this.template = found.template;
                        this.template.name.push_str("_copy");
                        this.look_for_name(cx);
                    }
                });
            }
            TemplateStart::Ready(name) => self.begin_with_ready(name, cx),
            TemplateStart::Flow(flow) => self.begin_with_flow(flow.clone(), cx),
        }
    }

    /// Opens a draft that was written while the form stood open, such as by an AI. Those
    /// that were there before are opened from the list.
    fn look_for_written(&mut self, cx: &mut Context<Self>) {
        let newest = only("state", "draft", 1);
        ask::<call::WhatsAppTemplates, _>(&self.frame, newest, cx, |this, page, cx| {
            let line = page.list.rows.into_iter().next();
            let written = line.as_ref().map_or(i64::MIN, |line| line.edited_at);
            let before = *this.draft.before.get_or_insert(written);
            if let Some(line) = line.filter(|_| written > before)
                && this.draft.key.is_none()
            {
                let key = TemplateKey {
                    name: line.name,
                    language: line.language,
                };
                this.read_draft(key, cx);
            }
        });
    }

    fn read_draft(&mut self, key: TemplateKey, cx: &mut Context<Self>) {
        let asked = template_of(&key);
        ask::<call::WhatsAppTemplate, _>(&self.frame, asked, cx, |this, found, cx| {
            this.take_found(key, found, cx);
        });
    }

    fn take_found(
        &mut self,
        key: TemplateKey,
        found: Option<TemplateFound>,
        cx: &mut Context<Self>,
    ) {
        // While it is on its way to Meta, the workspace says already that it is there.
        let busy = self.draft.keeping.is_some() || self.submitting.is_some();
        if let Some(found) = found.filter(|_| !busy) {
            self.take(key, found, cx);
        }
    }

    fn take(&mut self, key: TemplateKey, found: TemplateFound, cx: &mut Context<Self>) {
        self.active = found.state == TemplateState::Active;
        let begun = self.draft.key.is_none() && self.draft.kept != self.finished();
        if begun && self.start == TemplateStart::New {
            // Somebody began to write something of their own.
            return;
        }
        let at_meta = found.state != TemplateState::Draft;
        let edits = matches!(self.start, TemplateStart::Edit(_));
        if at_meta || (edits && self.draft.key.is_none()) {
            self.opened = Some(found.template.clone());
        }
        let first = self.draft.key.is_none();
        let unnamed = first && !at_meta && behind_no_name(&key.name).is_some();
        self.draft.key = Some(key);
        self.draft.at_meta = Some(at_meta);
        self.take_over(found.draft.unwrap_or(found.template), cx);
        if unnamed {
            self.template.name.clear();
            self.check();
        }
    }

    /// The workspace says this now. What was changed here since then stays.
    pub(super) fn take_over(&mut self, theirs: Template, cx: &mut Context<Self>) {
        let (buttons, kind) = (self.template.buttons.clone(), self.template.kind.clone());
        merge(&mut self.template, &self.draft.kept, &theirs);
        self.draft.kept = theirs;
        if self.template.buttons != buttons {
            self.forget_fields("buttons.");
        }
        if self.template.kind != kind {
            self.forget_fields(OF_KIND);
        }
        self.check();
        cx.notify();
    }

    /// The words of a ready template, to change them. It is an own template then.
    fn begin_with_ready(&mut self, name: &str, cx: &mut Context<Self>) {
        ask::<call::WhatsAppReadyTemplates, _>(&self.frame, named(name), cx, |this, found, cx| {
            let Some(ready) = found.rows.into_iter().next() else {
                return;
            };
            this.template = Template {
                name: own_name(&ready.template.name).to_string(),
                language: std::mem::take(&mut this.template.language),
                ready: None,
                ready_types: BTreeMap::new(),
                ..ready.template
            };
            for button in &mut this.template.buttons {
                if button.kind == ButtonKind::PhoneNumber && button.value.is_empty() {
                    button.country.clone_from(&this.beside.country);
                }
            }
            this.look_for_name(cx);
        });
    }

    /// A button opens a flow, with the words the flow has for the message.
    fn begin_with_flow(&mut self, flow: String, cx: &mut Context<Self>) {
        let name = ByName { name: flow };
        ask::<call::WhatsAppFlow, _>(&self.frame, name, cx, |this, found, cx| {
            let Some(flow) = found.map(|found| found.flow) else {
                return;
            };
            let mut button = this.new_button(ButtonKind::Flow, flow.label);
            button.value.clone_from(&flow.name);
            let letters = flow.name.chars().map(super::about::name_letter);
            this.template = Template {
                name: format!("{}_reminder", letters.collect::<String>()),
                category: Category::Utility,
                body: format!("Hi {{{{1}}}},\n\n{}", flow.text),
                buttons: vec![button],
                ..std::mem::take(&mut this.template)
            };
            this.look_for_name(cx);
        });
    }

    /// Something about templates changed in the workspace.
    pub(super) fn read_again(&mut self, cx: &mut Context<Self>) {
        match self.draft.key.clone() {
            Some(key) => self.read_draft(key, cx),
            None if self.start == TemplateStart::New => self.look_for_written(cx),
            None => {}
        }
    }

    /// Looks whether the name is free.
    fn look_for_name(&mut self, cx: &mut Context<Self>) {
        self.check();
        cx.notify();
        let key = key_of(&self.template);
        let asked = template_of(&key);
        ask::<call::WhatsAppTemplate, _>(&self.frame, asked, cx, |this, found, cx| {
            this.draft.taken = found.map(|_| key);
            this.check();
            cx.notify();
        });
    }

    /// Keeps the draft once nothing was changed for a moment.
    pub(super) fn keep_soon(&mut self, cx: &mut Context<Self>) {
        self.draft.touched = true;
        self.keep_after(PAUSE, cx);
    }

    fn keep_after(&mut self, pause: Duration, cx: &mut Context<Self>) {
        self.draft.pause = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            this.update(cx, |this, cx| this.keep(cx)).ok();
        }));
    }

    /// Keeps the draft now, when it has a name that is free.
    fn keep(&mut self, cx: &mut Context<Self>) {
        if self.submitting.is_some() {
            return;
        }
        if self.draft.keeping.is_some() {
            self.draft.again = true;
            return;
        }
        let Some((template, save)) = self.to_keep() else {
            self.draft.failed = false;
            cx.notify();
            return;
        };
        let key = key_of(&template);
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let kept = keep_as(store, save, cx);
        self.draft.keeping = Some(cx.spawn(async move |this, cx| {
            let kept = kept.await;
            let saved = matches!(kept, Kept::Saved(_)).then(|| key.clone());
            this.update(cx, |this, cx| this.kept(key, template, kept, cx))
                .ok();
            saved
        }));
    }

    /// What has to be kept, when something has to be and can be.
    fn to_keep(&self) -> Option<(Template, SaveTemplate)> {
        let template = self.to_be_kept();
        if template.name.is_empty() || template == self.draft.kept {
            return None;
        }
        Some((template.clone(), self.save_as(template)))
    }

    /// The template under the name that it is kept under until it gets one.
    fn to_be_kept(&self) -> Template {
        let mut template = self.to_send();
        if let Some(key) = self.draft.key.as_ref().filter(|_| template.name.is_empty()) {
            template.name.clone_from(&key.name);
        }
        template
    }

    /// The function that saves `template` in place of the draft that is there.
    pub(super) fn save_as(&self, template: Template) -> SaveTemplate {
        let was = self.draft.key.clone();
        SaveTemplate {
            was: was.map(|was| (was.name, was.language)),
            ..SaveTemplate::from_form(template)
        }
    }

    fn kept(&mut self, key: TemplateKey, sent: Template, kept: Kept, cx: &mut Context<Self>) {
        self.draft.keeping = None;
        self.draft.taken = None;
        let failed = matches!(kept, Kept::Failed);
        self.draft.failed = failed;
        match kept {
            Kept::Saved(saved) => {
                self.draft.saved(key, sent, saved.mistakes);
                self.take_over(saved.draft, cx);
            }
            Kept::Taken => self.draft.taken = Some(key),
            Kept::Failed => {}
        }
        if failed {
            self.keep_after(AGAIN, cx);
        }
        self.check();
        cx.notify();
        if std::mem::take(&mut self.draft.again) {
            self.keep(cx);
        }
    }

    /// Nobody looks at the form any more: what was changed last is kept too, also without a
    /// name or with one that others have.
    pub(super) fn left(&mut self, cx: &mut App) {
        let mut template = self.to_be_kept();
        let kept = template == self.draft.kept;
        let Some(store) = self.frame.store().filter(|_| self.draft.touched && !kept) else {
            return;
        };
        let (store, world) = (store.clone(), self.frame.world());
        let was = self.draft.key.clone();
        let mut was = was.map(|was| (was.name, was.language));
        let keeping = self.draft.hold();
        cx.spawn(async move |cx| {
            // What is being kept right now comes first, and may give it another name.
            if let Some(keeping) = keeping
                && let Some(key) = keeping.await
            {
                was = Some((key.name, key.language));
            }
            if template.name.is_empty() {
                template.name = NO_NAME.to_string();
            }
            let name = template.name.clone();
            keep_trying((&store, world), cx, async |cx| {
                let mut template = template.clone();
                for number in 2..=MOST_NUMBERS {
                    let save = SaveTemplate {
                        was: was.clone(),
                        ..SaveTemplate::from_form(template.clone())
                    };
                    match cx.update(|cx| keep_as(store.clone(), save, cx)).await {
                        Kept::Saved(_) => return true,
                        Kept::Failed => return false,
                        Kept::Taken => {}
                    }
                    template.name = numbered(&name, number);
                }
                true
            })
            .await;
        })
        .detach();
    }
}

/// What stands behind [`NO_NAME`] in the name of a template that nobody gave one: nothing, or
/// its number.
pub fn behind_no_name(name: &str) -> Option<&str> {
    let behind = name.strip_prefix(NO_NAME)?;
    let number = behind.strip_prefix('_').filter(|number| {
        let digits = number.bytes().all(|byte| byte.is_ascii_digit());
        digits && !number.is_empty()
    });
    number.or_else(|| behind.is_empty().then_some(""))
}

/// The name with a number behind it, as long as a name may be.
fn numbered(name: &str, number: u32) -> String {
    let behind = format!("_{number}");
    let room = LONGEST_NAME - behind.len();
    name.chars().take(room).chain(behind.chars()).collect()
}

/// Saves a draft in place of the one that `was` there, unless another template is called that.
fn keep_as(store: Entity<Store>, save: SaveTemplate, cx: &App) -> Task<Kept> {
    let asked = TemplateOf {
        name: save.name.clone(),
        language: save.language.clone(),
    };
    let same = save.was.as_ref() == Some(&(save.name.clone(), save.language.clone()));
    cx.spawn(async move |cx| {
        if !same {
            let found = cx.update(|cx| {
                let store = store.read(cx);
                store.whatsapp_ask::<call::WhatsAppTemplate>(asked, cx)
            });
            match found {
                Some(found) => match found.await {
                    Ok(None) => {}
                    Ok(Some(_)) => return Kept::Taken,
                    Err(_) => return Kept::Failed,
                },
                None => return Kept::Failed,
            }
        }
        let done = cx.update(|cx| store.read(cx).whatsapp_do::<SaveTemplate>(&save, cx));
        let Some(done) = done else {
            return Kept::Failed;
        };
        match done.await.ok().and_then(|done| done.gave) {
            Some(saved) => Kept::Saved(Box::new(saved)),
            None => Kept::Failed,
        }
    })
}
