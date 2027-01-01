//! Saving a flow as a draft, publishing it, and leading to what is still wrong in it.

use blank_whatsapp::{PublishFlow, rules::flow::LONGEST_LABEL, stops};
use gpui::{Bounds, Context, Pixels, Task, Window, point, px};

use super::{
    FlowForm,
    draft::{Kept, keep_as},
    words::{in_rules, of_part, place_of, read},
};
use crate::whatsapp::{
    Place,
    template_form::{fields::Field, submit::run},
};

/// What a flow is called that is saved without a name.
const NO_NAME: &str = "No name";
/// What its message says until somebody writes something else.
const MESSAGE: &str = "Please fill in this form.";
/// The room kept under a part that is brought into sight.
const ROOM_UNDER: f32 = 12.0;

/// The flow is being saved, and published after that.
pub struct Finishing {
    pub publish: bool,
    /// Missing while a picture is still on its way to the workspace.
    task: Option<Task<()>>,
}

/// A field that is to be brought into sight and held, once it is drawn.
pub struct Wanted {
    at: String,
    /// It is put in the middle. Otherwise only so much is scrolled that its part can be seen.
    centered: bool,
}

impl FlowForm {
    /// Publishes the flow, or shows what is wrong with it.
    pub(super) fn publish(&mut self, cx: &mut Context<Self>) {
        if self.finishing.is_some() {
            return;
        }
        if self.mistakes.submit().is_some() {
            self.refused.clear();
            self.show_first(cx);
            return;
        }
        self.finish(true, cx);
    }

    /// Saves the flow, and publishes it when that is wanted. Its panel shows after that.
    pub(super) fn finish(&mut self, publish: bool, cx: &mut Context<Self>) {
        if self.finishing.is_some() {
            return;
        }
        self.refused.clear();
        self.fill_in();
        self.finishing = Some(Finishing {
            publish,
            task: None,
        });
        self.finish_when_due(cx);
        cx.notify();
    }

    /// Puts something in the places that nobody filled in.
    fn fill_in(&mut self) {
        let flow = &mut self.flow;
        if flow.name.trim().is_empty() {
            flow.name = NO_NAME.to_string();
        }
        if flow.text.trim().is_empty() {
            flow.text = MESSAGE.to_string();
        }
        if flow.label.trim().is_empty() {
            let start: String = flow.name.trim().chars().take(LONGEST_LABEL).collect();
            flow.label = start.trim_end().to_string();
        }
    }

    /// Goes on with saving once all pictures are in the workspace.
    pub(super) fn finish_when_due(&mut self, cx: &mut Context<Self>) {
        let waits = |doing: &&mut Finishing| doing.task.is_none();
        if self.pictures.is_busy() || self.finishing.as_mut().filter(waits).is_none() {
            return;
        }
        let Some(store) = self.frame.store().cloned() else {
            self.finishing = None;
            return;
        };
        let publish = self.finishing.as_ref().is_some_and(|doing| doing.publish);
        let keeping = self.draft.hold();
        let task = cx.spawn(async move |this, cx| {
            if let Some(keeping) = keeping {
                keeping.await;
            }
            let sent = this.update(cx, |this, _| (this.to_send(), this.draft.name.clone()));
            let Ok((flow, was)) = sent else {
                return;
            };
            let kept = cx.update(|cx| keep_as(store.clone(), flow.clone(), was, cx));
            let mut kept = kept.await;
            let mut done = match &kept {
                Kept::Saved(saved) => !publish || !stops(&saved.mistakes),
                _ => false,
            };
            let mut refused = Vec::new();
            if done && publish {
                let name = PublishFlow {
                    name: flow.name.clone(),
                };
                let published = store.update(cx, |store, cx| run::<PublishFlow>(store, &name, cx));
                if let Err(why) = published.await {
                    done = false;
                    refused = why;
                }
            }
            if let Kept::Refused(why) = &mut kept {
                refused.append(why);
            }
            this.update(cx, |this, cx| {
                this.finishing = None;
                cx.notify();
                if done {
                    return this.frame.open(Place::Flow { flow: flow.name }, cx);
                }
                this.saved(flow.clone(), &kept, cx);
                let (placed, rest) = refused.into_iter().partition(|one| one.at.is_some());
                this.refused = rest;
                if !this.refused.is_empty() {
                    this.scroll.set_offset(point(px(0.0), px(0.0)));
                }
                let placed: Vec<_> = placed;
                if !placed.is_empty() {
                    this.draft.take_wrong(&flow, placed);
                    this.check();
                }
                this.mistakes.submit();
                this.show_first(cx);
            })
            .ok();
        });
        if let Some(doing) = &mut self.finishing {
            doing.task = Some(task);
        }
    }

    /// Brings the first field that has to be put right into sight, and holds it.
    pub(super) fn show_first(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(at) = self.mistakes.first().and_then(|first| first.at.clone()) else {
            return;
        };
        if let Some((screen, part)) = place_of(&at)
            && screen < self.flow.screens.len()
        {
            self.show_screen(screen, cx);
            self.part = part;
        }
        self.wanted = Some(Wanted { at, centered: true });
    }

    /// Holds the field at `at` once it is drawn, with its part in sight.
    pub(super) fn go_to(&mut self, at: String, cx: &mut Context<Self>) {
        let centered = false;
        self.wanted = Some(Wanted { at, centered });
        cx.notify();
    }

    /// Call it while the form is drawn: what is wanted has its place in the next frame.
    pub(super) fn follow_wanted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        cx.on_next_frame(window, move |this, window, cx| {
            this.hold(&wanted, window, cx);
        });
    }

    fn hold(&mut self, wanted: &Wanted, window: &mut Window, cx: &mut Context<Self>) {
        let at = &wanted.at;
        if wanted.centered {
            if let Some(place) = self.place(in_rules(at)) {
                let middle = self.scroll.bounds().center().y;
                self.scroll_by(place.center().y - middle);
            }
        } else if let Some((screen, Some(part))) = place_of(at)
            && let Some(block) = self.place(&of_part(screen, part, ""))
        {
            self.bring(block);
        }
        // The options of a question are one place, and each is a field.
        let mut empty = (0..).map(|option| format!("{at}.{option}"));
        let option = empty.find(|at| read(&self.flow, at).is_none_or(|words| words.is_empty()));
        let first = || self.fields.get(&format!("{at}.0"));
        let field = self.fields.get(at);
        let field = field.or_else(|| self.fields.get(&option?)).or_else(first);
        if let Some(focus) = field.map(|(field, _): &(Field, _)| field.focus(cx)) {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Scrolls only so far that the whole of `block` can be seen.
    fn bring(&self, block: Bounds<Pixels>) {
        let view = self.scroll.bounds();
        let under = block.bottom() + px(ROOM_UNDER) - view.bottom();
        let over = block.top() - view.top();
        if over < px(0.0) {
            self.scroll_by(over);
        } else if under > px(0.0) {
            self.scroll_by(under.min(over));
        }
    }

    fn scroll_by(&self, way: Pixels) {
        let now = self.scroll.offset();
        let most = -self.scroll.max_offset().y;
        let top = (now.y - way).clamp(most, px(0.0));
        self.scroll.set_offset(point(now.x, top));
    }
}
