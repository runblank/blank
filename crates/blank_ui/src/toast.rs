//! Toasts: short lines that tell the person something happened and leave by themselves.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use blank_theme::ActiveTheme;
use gpui::{
    Animation, AnimationExt, AnyElement, BoxShadow, ClickEvent, Context, EventEmitter, FocusHandle,
    IntoElement, Render, SharedString, Task, Window, div, point, prelude::*, px,
};

use crate::motion::{self, Appear, CLOSE, OPEN, Side};
use crate::{Button, Mark, MarkKind, TextStyles};

/// How long a toast stays before it fades away.
const STAY: Duration = Duration::from_millis(4000);
/// How long a toast with an action stays before it fades away.
const STAY_WITH_ACTION: Duration = Duration::from_millis(8000);
/// How long a toast that says what went wrong stays at least, and how long for each letter.
const STAY_WITH_REASON: Duration = Duration::from_millis(8000);
const STAY_FOR_LETTER: Duration = Duration::from_millis(60);
/// How long a toast takes to fade away.
const FADE: Duration = Duration::from_millis(200);
/// How many toasts stand in the stack at once.
const MAX_SHOWN: usize = 3;
/// The largest width of a toast.
const MAX_WIDTH: f32 = 480.0;
/// How far apart the toasts in the stack stand.
const STACK_GAP: f32 = 8.0;
/// How many lines the reason in a toast has at most.
const MAX_LINES: usize = 4;
/// The room the stack keeps, so its top stays still and older toasts glide up from their
/// places when a new one comes in under them. It holds the most toasts with the most lines.
const STACK_ROOM: f32 = 286.0;
/// How far a tone mark stands from the words.
const MARK_GAP: f32 = 9.0;
/// How large the check or mark in front of the words is.
const MARK_SIZE: f32 = 16.0;
/// How far an action stands from the words.
const ACTION_GAP: f32 = 7.0;

/// The tone of a [`Toast`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastTone {
    /// A plain line, with no mark.
    #[default]
    Plain,
    /// Something went well: a check stands before the words.
    Good,
    /// Something went wrong: a cross stands before the words.
    Bad,
}

/// One short line that tells the person something happened.
#[derive(Clone)]
pub struct Toast {
    id: u64,
    words: SharedString,
    tone: ToastTone,
    action: Option<SharedString>,
}

impl Toast {
    /// Creates a plain toast with an id the owner uses to tell it apart, and its words.
    pub fn new(id: u64, words: impl Into<SharedString>) -> Self {
        Self {
            id,
            words: words.into(),
            tone: ToastTone::Plain,
            action: None,
        }
    }

    /// Sets the toast's tone.
    pub fn tone(mut self, tone: ToastTone) -> Self {
        self.tone = tone;
        self
    }

    /// Adds one action such as `Undo` or `Show` that can be clicked.
    pub fn action(mut self, label: impl Into<SharedString>) -> Self {
        self.action = Some(label.into());
        self
    }
}

/// One toast still in the stack, as it stands at a given moment.
#[derive(Clone)]
pub struct ShownToast {
    toast: Toast,
    fade: Option<f32>,
}

impl ShownToast {
    /// The toast that stands.
    pub fn toast(&self) -> &Toast {
        &self.toast
    }

    /// How far the toast has faded, from 0 to 1, while it fades; `None` while it stands
    /// fully shown.
    pub fn fade(&self) -> Option<f32> {
        self.fade
    }
}

impl Toast {
    /// How long the toast stays before it starts to fade.
    fn stays(&self) -> Duration {
        if self.tone == ToastTone::Bad {
            let letters = self.words.chars().count() as u32;
            STAY_WITH_REASON.max(STAY_FOR_LETTER * letters)
        } else if self.action.is_some() {
            STAY_WITH_ACTION
        } else {
            STAY
        }
    }
}

/// A toast in the queue, with the moment it starts to fade.
struct QueuedToast {
    toast: Toast,
    leaves: Duration,
    /// The mouse is over it, or its action has the keyboard, so it stays.
    held: bool,
}

impl QueuedToast {
    /// The moment the toast starts to fade. `None` while it is held.
    fn expires_at(&self) -> Option<Duration> {
        (!self.held).then_some(self.leaves)
    }

    /// Whether the toast is gone at `now`, once `fade` is over too.
    fn is_gone(&self, now: Duration, fade: Duration) -> bool {
        self.expires_at()
            .is_some_and(|expires| now >= expires + fade)
    }
}

/// The plain rule for which toasts stand at a given moment. It takes the time as a value
/// so it can be tested without a window.
#[derive(Default)]
pub struct ToastQueue {
    entries: Vec<QueuedToast>,
}

impl ToastQueue {
    /// Adds a toast at `now`, dropping the oldest when a fourth arrives.
    pub fn push(&mut self, toast: Toast, now: Duration) {
        self.entries.retain(|entry| !entry.is_gone(now, FADE));
        self.entries.push(QueuedToast {
            leaves: now + toast.stays(),
            toast,
            held: false,
        });
        while self.entries.len() > MAX_SHOWN {
            self.entries.remove(0);
        }
    }

    /// Drops the toast with `id` at once, as when its action was clicked.
    pub fn dismiss(&mut self, id: u64) {
        self.entries.retain(|entry| entry.toast.id != id);
    }

    /// Keeps the toast with `id` while the mouse or the keyboard is `over` it. Once they move
    /// on it leaves, when its time is over. Returns whether that changed.
    pub fn hold(&mut self, id: u64, over: bool, now: Duration) -> bool {
        let mut entries = self.entries.iter_mut();
        let entry = entries.find(|entry| entry.toast.id == id && entry.held != over);
        let Some(entry) = entry else { return false };
        entry.held = over;
        entry.leaves = entry.leaves.max(now);
        true
    }

    /// Lets the toast with `id` leave now.
    pub fn let_go(&mut self, id: u64, now: Duration) {
        let mut entries = self.entries.iter_mut();
        if let Some(entry) = entries.find(|entry| entry.toast.id == id) {
            entry.held = false;
            entry.leaves = entry.leaves.min(now);
        }
    }

    /// Drops the toasts that are gone by `now`.
    pub fn prune(&mut self, now: Duration, reduce_motion: bool) {
        let fade = if reduce_motion { Duration::ZERO } else { FADE };
        self.entries.retain(|entry| !entry.is_gone(now, fade));
    }

    /// The toasts that stand at `now`, oldest first.
    pub fn shown(&self, now: Duration, reduce_motion: bool) -> Vec<ShownToast> {
        let mut shown = Vec::new();
        let takes = if reduce_motion { Duration::ZERO } else { FADE };
        for entry in self.entries.iter().filter(|it| !it.is_gone(now, takes)) {
            let fading = entry.expires_at().filter(|expires| now >= *expires);
            let fade = fading.map(|expires| {
                ((now - expires).as_secs_f32() / FADE.as_secs_f32()).clamp(0.0, 1.0)
            });
            shown.push(ShownToast {
                toast: entry.toast.clone(),
                fade,
            });
        }
        shown
    }

    /// The next moment something changes in the stack after `now`.
    pub fn next_wake(&self, now: Duration, reduce_motion: bool) -> Option<Duration> {
        self.entries
            .iter()
            .filter_map(|entry| {
                let expires = entry.expires_at()?;
                if reduce_motion {
                    (now < expires).then_some(expires)
                } else if now < expires {
                    Some(expires)
                } else if now < expires + FADE {
                    Some(expires + FADE)
                } else {
                    None
                }
            })
            .min()
    }
}

/// What a [`ToastHolder`] tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastEvent {
    /// The action on the toast with this id was clicked.
    Action(u64),
}

/// The owner of the toast stack. Create it with `cx.new(|cx| ToastHolder::new(cx))`.
pub struct ToastHolder {
    queue: ToastQueue,
    /// What has the keyboard for the action of each toast that stands.
    actions: HashMap<u64, FocusHandle>,
    started: Instant,
    timer: Option<Task<()>>,
    space: motion::GlideSpace,
}

impl ToastHolder {
    /// Creates an empty stack.
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            queue: ToastQueue::default(),
            actions: HashMap::new(),
            started: Instant::now(),
            timer: None,
            space: motion::GlideSpace::new(),
        }
    }

    /// Takes a new toast and shows it at the bottom of the stack.
    pub fn push(&mut self, toast: Toast, cx: &mut Context<Self>) {
        let now = self.elapsed();
        if toast.action.is_some() {
            self.actions.insert(toast.id, cx.focus_handle());
        }
        self.queue.push(toast, now);
        let entries = &self.queue.entries;
        self.actions
            .retain(|id, _| entries.iter().any(|entry| entry.toast.id == *id));
        self.look_again(cx);
    }

    /// Keeps a toast while its action has the keyboard.
    fn hold_by_keyboard(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = self.elapsed();
        let mut changed = false;
        for (id, focus) in &self.actions {
            let plain = |entry: &&QueuedToast| entry.toast.tone != ToastTone::Bad;
            let mut entries = self.queue.entries.iter().filter(plain);
            if entries.any(|entry| entry.toast.id == *id) {
                changed |= self.queue.hold(*id, focus.is_focused(window), now);
            }
        }
        if changed {
            self.timer = None;
            self.ensure_timer(cx);
        }
    }

    /// The time since the holder was made.
    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Drops the toast whose action was clicked and tells the owner which toast it was.
    fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        self.queue.dismiss(id);
        cx.emit(ToastEvent::Action(id));
        cx.notify();
    }

    /// The mouse came over the toast with this id, or moved on.
    fn hold(&mut self, id: u64, over: bool, cx: &mut Context<Self>) {
        let now = self.elapsed();
        self.queue.hold(id, over, now);
        self.look_again(cx);
    }

    /// Somebody pressed the toast with this id away.
    fn let_go(&mut self, id: u64, cx: &mut Context<Self>) {
        let now = self.elapsed();
        self.queue.let_go(id, now);
        self.look_again(cx);
    }

    /// The toasts leave at other moments than the timer waits for.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.ensure_timer(cx);
        cx.notify();
    }

    /// The time until the next toast changes, dropping those already gone.
    fn next_delay(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let now = self.elapsed();
        let reduce_motion = cx.reduce_motion();
        self.queue.prune(now, reduce_motion);
        self.queue
            .next_wake(now, reduce_motion)
            .map(|at| at.saturating_sub(now))
    }

    /// Starts the timer that wakes when a toast starts to fade or leaves.
    fn ensure_timer(&mut self, cx: &mut Context<Self>) {
        if self.timer.is_some() {
            return;
        }
        self.timer = Some(cx.spawn(async move |this, cx| {
            loop {
                let delay = match this.update(cx, |this, cx| this.next_delay(cx)) {
                    Ok(delay) => delay,
                    Err(_) => return,
                };
                let Some(delay) = delay else {
                    break;
                };
                cx.background_executor().timer(delay).await;
                if this
                    .update(cx, |this, cx| {
                        let now = this.elapsed();
                        let reduce_motion = cx.reduce_motion();
                        this.queue.prune(now, reduce_motion);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |this, _cx| {
                this.timer = None;
            });
        }));
    }
}

impl Render for ToastHolder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.hold_by_keyboard(window, cx);
        let colors = cx.theme().colors;
        let now = self.elapsed();
        let reduce_motion = cx.reduce_motion();
        let shown = self.queue.shown(now, reduce_motion);

        let toasts = shown
            .into_iter()
            .map(|shown| {
                let Toast {
                    id,
                    words,
                    tone,
                    action,
                } = shown.toast;
                let mark = match tone {
                    ToastTone::Plain => None,
                    ToastTone::Good => Some(MarkKind::Check),
                    ToastTone::Bad => Some(MarkKind::Fail),
                };

                // What went wrong has to be read to its end.
                let reason = tone == ToastTone::Bad;
                let mut words_row = div().flex().items_center().gap(px(MARK_GAP)).min_w_0();
                if let Some(kind) = mark {
                    let mark = Mark::new(kind).size(MARK_SIZE);
                    let beside_first_line = div().flex_none().mt(px(1.0)).mb(px(1.0));
                    words_row = match reason {
                        true => words_row.items_start().child(beside_first_line.child(mark)),
                        false => words_row.child(mark),
                    };
                }
                let mut hasher = DefaultHasher::new();
                (id, words.as_ref()).hash(&mut hasher);
                let words_key = hasher.finish();
                words_row = words_row.child(Appear::new(
                    ("toast-words", words_key),
                    div()
                        .min_w_0()
                        .map(|this| match reason {
                            true => this.text_ellipsis().line_clamp(MAX_LINES),
                            false => this.truncate(),
                        })
                        .text_body()
                        .text_color(colors.ink)
                        .child(words),
                ));

                let has_action = action.is_some();
                let mut toast = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(ACTION_GAP))
                    .max_w(px(MAX_WIDTH))
                    .map(|this| match reason {
                        true => this.min_h(px(36.0)).py(px(8.0)),
                        false => this.h(px(36.0)),
                    })
                    .pl(px(12.0))
                    .pr(if has_action { px(4.0) } else { px(12.0) })
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(colors.edge)
                    .bg(colors.raise)
                    .shadow(vec![
                        BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0)),
                    ])
                    .child(words_row);

                if let Some(label) = action {
                    let button = Button::new(("toast-action", id), label)
                        .quiet()
                        .low(24.0)
                        .when_some(self.actions.get(&id), |this, focus| this.by_keyboard(focus))
                        .on_click(cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                            this.dismiss(id, cx);
                        }));
                    toast = toast.child(div().flex_none().child(button));
                }

                let body: AnyElement = match shown.fade {
                    Some(_) if !reduce_motion => toast
                        .with_animation(
                            ("toast-fade", id),
                            Animation::new(CLOSE),
                            |toast, delta| toast.opacity(1.0 - delta),
                        )
                        .into_any_element(),
                    _ => toast.into_any_element(),
                };
                let body = div().id(("toast", id)).child(body).when(reason, |this| {
                    this.occlude()
                        .on_hover(cx.listener(move |this, over, _, cx| this.hold(id, *over, cx)))
                        .on_click(cx.listener(move |this, _, _, cx| this.let_go(id, cx)))
                });
                let appear = Appear::new(("toast-appear", id), body)
                    .from(Side::Below)
                    .distance(8.0)
                    .duration(OPEN);
                self.space
                    .glide(("toast-glide", id), appear)
                    .ground(colors.raise)
                    .ground_radius(px(8.0))
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        let stack = div()
            .w_full()
            .flex()
            .flex_col()
            .items_end()
            .justify_end()
            .h(px(STACK_ROOM))
            .gap(px(STACK_GAP))
            .children(toasts);
        self.space.frame(point(px(0.0), px(0.0)), stack)
    }
}

impl EventEmitter<ToastEvent> for ToastHolder {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fourth_toast_pushes_the_oldest_out_and_toasts_leave_on_time() {
        let at = |millis: u64| Duration::from_millis(millis);
        let mut queue = ToastQueue::default();
        queue.push(Toast::new(1, "One."), at(0));
        queue.push(Toast::new(2, "Two.").action("Undo"), at(0));
        queue.push(Toast::new(3, "Three."), at(0));
        assert_eq!(
            queue
                .shown(at(0), false)
                .iter()
                .map(|shown| shown.toast().id)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );

        queue.push(Toast::new(4, "Four."), at(0));
        assert_eq!(
            queue
                .shown(at(0), false)
                .iter()
                .map(|shown| shown.toast().id)
                .collect::<Vec<_>>(),
            vec![2, 3, 4]
        );

        let fading = queue.shown(at(4_100), false);
        assert_eq!(fading.len(), 3);
        assert!(fading[0].fade().is_none());
        assert!(fading[1].fade().is_some());
        assert_eq!(
            queue
                .shown(at(4_200), false)
                .iter()
                .map(|shown| shown.toast().id)
                .collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(queue.next_wake(at(0), false), Some(at(4_000)));
        assert_eq!(queue.next_wake(at(4_000), false), Some(at(4_200)));
        assert_eq!(queue.next_wake(at(4_200), false), Some(at(8_000)));

        assert_eq!(queue.shown(at(8_199), false).len(), 1);
        let gone = queue.shown(at(8_200), false);
        assert!(gone.is_empty());

        queue.push(Toast::new(5, "Five."), at(0));
        assert_eq!(queue.shown(at(4_000), true).len(), 0);

        queue.push(Toast::new(7, "Why.").tone(ToastTone::Bad), at(0));
        queue.hold(7, true, at(1_000));
        assert_eq!(queue.shown(at(60_000), false).len(), 1);
        assert_eq!(queue.next_wake(at(4_200), false), None);
        queue.hold(7, false, at(2_000));
        assert_eq!(queue.next_wake(at(4_200), false), Some(at(8_000)));
        queue.let_go(7, at(5_000));
        assert!(queue.shown(at(5_200), false).is_empty());

        let mut queue = ToastQueue::default();
        queue.push(Toast::new(6, "Six."), at(0));
        queue.dismiss(6);
        assert!(queue.shown(at(0), false).is_empty());
    }
}
