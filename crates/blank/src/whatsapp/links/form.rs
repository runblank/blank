//! What the forms for getting people to write share: what is wrong with what stands in them,
//! and saving it.

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use blank_whatsapp::{Function, Refusal};
use gpui::{
    AnyElement, App, Context, FocusHandle, IntoElement, SharedString, Task, Window, div,
    prelude::*, px,
};

use crate::whatsapp::{
    Frame, PlaceView,
    frame::first_why,
    parts::{FormFieldEvent, Mistakes},
    write::send::run,
};

/// How far somebody is with a form.
#[derive(Default)]
pub struct Progress {
    pub mistakes: Mistakes,
    /// What only the workspace knows, such as that a name is taken, for what stands in the
    /// fields now.
    pub known: Vec<Refusal>,
    /// What was refused when it was saved, until something changes.
    pub refused: Vec<Refusal>,
    checking: Option<Task<()>>,
    pub saving: Option<Task<()>>,
}

impl Progress {
    /// What was refused and belongs to no field of the form.
    pub fn stands_alone<F: Form>(&self, form: &F, cx: &App) -> Option<&Refusal> {
        let has_field = |one: &&Refusal| {
            let at = one.at.as_deref();
            at.and_then(|at| form.field(at, cx)).is_some()
        };
        self.refused.iter().find(|one| !has_field(one))
    }

    /// Whether it is being saved right now.
    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Why it was not saved, in words.
    pub fn why(&self) -> Option<SharedString> {
        first_why(&self.refused)
    }
}

/// A form whose fields go by the names their mistakes have.
pub trait Form: PlaceView {
    /// The function that saves it.
    type Saves: Function;

    fn frame(&self) -> &Frame;
    fn progress(&mut self) -> &mut Progress;
    fn made(&self) -> &Progress;

    /// Everything that is wrong with what stands in the fields, as far as it can be seen
    /// without asking the workspace.
    fn wrong(&self, cx: &App) -> Vec<Refusal>;

    /// What holds the keyboard in the field of this name.
    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle>;

    /// Marks the fields with a mistake red.
    fn mark(&self, cx: &mut Context<Self>);

    /// What stands in the fields, ready to be saved.
    fn filled(&self, cx: &App) -> <Self::Saves as Function>::With;

    /// It was saved.
    fn saved(&mut self, cx: &mut Context<Self>);

    /// It was refused, which the form shows by itself.
    fn not_saved(&mut self, _refused: &[Refusal], _cx: &mut Context<Self>) {}

    /// Somebody types in a field, paused or left it.
    fn touched(&mut self, name: &str, filled: bool, event: FormFieldEvent, cx: &mut Context<Self>) {
        let progress = self.progress();
        match event {
            FormFieldEvent::Changed => {
                progress.mistakes.typed(name);
                progress.refused.clear();
                progress.known.retain(|one| one.at.as_deref() != Some(name));
                // What is asked already is about other words.
                progress.checking = None;
            }
            FormFieldEvent::Paused => progress.mistakes.paused(),
            FormFieldEvent::Left => progress.mistakes.left(name, filled),
            FormFieldEvent::VariableWanted | FormFieldEvent::Removed => return,
        }
        if event != FormFieldEvent::Changed {
            self.ask_workspace(cx);
        }
        self.check(cx);
    }

    /// Finds again what is wrong, and marks the fields.
    fn check(&mut self, cx: &mut Context<Self>) {
        let mut wrong = self.wrong(cx);
        let made = self.made();
        for one in made.known.iter().chain(&made.refused) {
            let at = one.at.as_deref();
            let has_field = at.and_then(|at| self.field(at, cx)).is_some();
            if has_field && !wrong.iter().any(|known| known.why == one.why) {
                wrong.push(one.clone());
            }
        }
        self.progress().mistakes.set(wrong);
        self.mark(cx);
        cx.notify();
    }

    /// Asks the workspace what else is wrong, such as a name that is taken.
    fn ask_workspace(&mut self, cx: &mut Context<Self>) {
        let with = self.filled(cx);
        let store = self.frame().store().map(|store| store.read(cx));
        let Some(asked) = store.and_then(|store| store.whatsapp_check::<Self::Saves>(&with, cx))
        else {
            return;
        };
        self.progress().checking = Some(cx.spawn(async move |this, cx| {
            if let Ok(answer) = asked.await {
                this.update(cx, |this, cx| {
                    this.progress().known = answer.refused;
                    this.check(cx);
                })
                .ok();
            }
        }));
    }

    /// Brings the first field with a mistake into sight. Returns whether there was one.
    fn go_to_mistake(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(first) = self.progress().mistakes.submit() else {
            return false;
        };
        let first = first.at.clone();
        if let Some(focus) = first.and_then(|name| self.field(&name, cx)) {
            window.focus(&focus, cx);
        }
        self.mark(cx);
        cx.notify();
        true
    }

    /// What has to be saved. `None` when nothing was changed.
    fn changes(&self, cx: &App) -> Option<<Self::Saves as Function>::With> {
        Some(self.filled(cx))
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>)
    where
        <Self::Saves as Function>::Gives: Send + 'static,
    {
        self.progress().refused.clear();
        self.check(cx);
        if self.made().saving.is_some() || self.go_to_mistake(window, cx) {
            return;
        }
        match self.changes(cx) {
            Some(with) => self.run::<Self::Saves>(&with, Self::saved, cx),
            None => self.saved(cx),
        }
    }

    /// Runs a function for the form. What it refuses is shown, and otherwise it goes on with
    /// `done`.
    fn run<F: Function>(
        &mut self,
        with: &F::With,
        done: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) where
        F::Gives: Send + 'static,
    {
        let Some(run) = self.frame().store().map(|store| run::<F>(store, with, cx)) else {
            return;
        };
        self.progress().saving = Some(cx.spawn(async move |this, cx| {
            let refused = run.await;
            this.update(cx, |this, cx| {
                this.progress().saving = None;
                if refused.is_empty() {
                    return done(this, cx);
                }
                this.not_saved(&refused, cx);
                this.progress().refused = refused;
                this.check(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// The button that saves the form, and before it how much is left to fix. `off` turns the
    /// button off while nothing would come of it.
    fn save_button(
        &mut self,
        words: &'static str,
        off: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement>
    where
        <Self::Saves as Function>::Gives: Send + 'static,
    {
        let made = self.made();
        let to_fix = made.mistakes.to_fix();
        let says: Option<SharedString> = match made.stands_alone(self, cx) {
            Some(refused) => Some(refused.why.clone().into()),
            None => (to_fix > 0).then(|| format!("{to_fix} to fix").into()),
        };
        let saving = made.saving.is_some();
        let says = says.map(|says| {
            div()
                .id("to-fix")
                .mr(px(2.0))
                .text_strong()
                .text_color(cx.theme().colors.bad)
                .cursor_pointer()
                .hover(|style| style.underline())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.go_to_mistake(window, cx);
                }))
                .child(says)
                .into_any_element()
        });
        let save = Button::new("save-form", words)
            .working(saving)
            .disabled(off)
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        says.into_iter().chain([save.into_any_element()]).collect()
    }
}
