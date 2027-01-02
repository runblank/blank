use std::{ops::Range, time::Duration};

use blank_theme::ActiveTheme;
use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla,
    KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    Pixels, Point, ScrollEvent, SharedString, Style, Subscription, Task, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, WrappedLine, actions, div, fill, point, prelude::*, px,
    relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::TextStyles;
use crate::field::field_frame;
use crate::text_input::fitting;

actions!(
    long_text,
    [
        Backspace,
        Delete,
        Left,
        Right,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        DeleteWordBack,
        LogicalHome,
        LogicalEnd,
        SelectLogicalHome,
        SelectLogicalEnd,
        TextHome,
        TextEnd,
        SelectTextHome,
        SelectTextEnd,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectHome,
        SelectEnd,
        Up,
        Down,
        PageUp,
        PageDown,
        Home,
        End,
        Enter,
        Submit,
        Escape,
        SelectAll,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
    ]
);

/// Events emitted by a [`LongTextInput`].
#[derive(Clone, PartialEq, Eq)]
pub enum LongTextInputEvent {
    /// The text changed.
    Changed,
    /// Cmd+Enter (Ctrl+Enter off the Mac) was pressed. Carries the text.
    Submitted(String),
    /// Esc was pressed. The field put back the text it had when it got the keyboard.
    Cancelled,
}

/// How long the caret stays on, and then off, while a field has the keyboard.
const CARET_BLINK: Duration = Duration::from_millis(500);

/// The height of one line of text.
const LINE_HEIGHT: f32 = 20.0;

/// The most lines a field grows to unless the caller says otherwise.
const DEFAULT_MAX_LINES: usize = 6;

/// The words that came from speech, from `start` to `end`. Words before `settled_end` are
/// settled and look like normal text; words after it are still coming in.
#[derive(Clone, Copy)]
struct SpokenRun {
    start: usize,
    settled_end: usize,
    end: usize,
    /// Whether a space was put before the run so it did not touch typed words.
    leading_space: bool,
}

/// Which side of a soft wrap boundary the caret is drawn on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WrapSide {
    /// The end of the earlier wrapped row.
    Earlier,
    /// The start of the later wrapped row.
    Later,
}

/// A text field of several lines. A GPUI entity: create it with
/// `cx.new(|cx| LongTextInput::new(window, cx).with_text("A note"))`.
pub struct LongTextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    max_lines: usize,
    line_height: f32,
    /// The most UTF-16 units that can be typed.
    max_length: Option<usize>,
    /// The least height of a field without a box of its own. `None` draws the box.
    unboxed: Option<Pixels>,
    /// The color of the text and the caret, where it isn't Blank's own.
    ink: Option<Hsla>,
    disabled: bool,
    /// Whether Enter sends the text instead of making a new line. Shift+Enter still makes
    /// a new line.
    submit_on_enter: bool,
    /// Whether the field keeps its words and takes no edits, without looking switched off.
    read_only: bool,
    /// Whether Escape leaves the words as they are for the holder to handle.
    escape_leaves_text: bool,
    /// Whether a key that finds nothing to do in the field goes on to the holder.
    passes_keys_on: bool,
    /// The text the field had when it got the keyboard, for Esc to put back.
    baseline: SharedString,
    /// The spoken words in the field, when there are any.
    spoken: Option<SpokenRun>,
    selected_range: Range<usize>,
    selection_reversed: bool,
    /// Which side of a soft wrap boundary the caret is on.
    wrap_side: WrapSide,
    marked_range: Option<Range<usize>>,
    last_lines: Option<Vec<WrappedLine>>,
    last_shaped: Option<SharedString>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    scroll_offset: Pixels,
    /// Whether the next paint should bring the caret into view.
    caret_needs_view: bool,
    caret_on: bool,
    blink: Option<Task<()>>,
    _focus: [Subscription; 2],
}

impl LongTextInput {
    /// Creates an empty field.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(true);
        let focus = [
            cx.on_focus(&focus_handle, window, |this, _window, cx| {
                this.baseline = this.content.clone();
                this.start_blink(cx)
            }),
            cx.on_blur(&focus_handle, window, |this, _window, cx| {
                this.stop_blink(cx)
            }),
        ];
        Self {
            focus_handle,
            content: "".into(),
            placeholder: "".into(),
            max_lines: DEFAULT_MAX_LINES,
            line_height: LINE_HEIGHT,
            max_length: None,
            unboxed: None,
            ink: None,
            disabled: false,
            submit_on_enter: false,
            read_only: false,
            escape_leaves_text: false,
            passes_keys_on: false,
            baseline: "".into(),
            spoken: None,
            selected_range: 0..0,
            selection_reversed: false,
            wrap_side: WrapSide::Earlier,
            marked_range: None,
            last_lines: None,
            last_shaped: None,
            last_bounds: None,
            is_selecting: false,
            scroll_offset: px(0.0),
            caret_needs_view: true,
            caret_on: true,
            blink: None,
            _focus: focus,
        }
    }

    /// Builder: the text the field starts with.
    pub fn with_text(mut self, text: impl AsRef<str>) -> Self {
        let text = normalize_text(text.as_ref());
        self.content = text.into();
        let end = self.content.len();
        self.selected_range = end..end;
        self.wrap_side = WrapSide::Earlier;
        self.baseline = self.content.clone();
        self
    }

    /// Builder: the quiet words shown while the field is empty.
    pub fn with_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Builder: the most lines the box grows to. It is 6 by default.
    pub fn with_max_lines(mut self, max_lines: usize) -> Self {
        self.max_lines = max_lines.max(1);
        self
    }

    /// Builder: takes no more than this many characters, counted as the web counts them: an
    /// emoji is two. Text that is set is never cut.
    pub fn with_max_length(mut self, max_length: usize) -> Self {
        self.max_length = Some(max_length);
        self
    }

    /// Changes how many characters it takes.
    pub fn set_max_length(&mut self, max_length: usize) {
        self.max_length = Some(max_length);
    }

    /// Builder: how high one line is. It is 20 px by default.
    pub fn with_line_height(mut self, line_height: f32) -> Self {
        self.line_height = line_height;
        self
    }

    /// Changes the quiet words shown while the field is empty.
    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let placeholder = placeholder.into();
        if self.placeholder != placeholder {
            self.placeholder = placeholder;
            cx.notify();
        }
    }

    /// Builder: draws the text without a box, on what is behind it, at least this high.
    pub fn unboxed(mut self, min_height: Pixels) -> Self {
        self.unboxed = Some(min_height);
        self
    }

    /// Builder: another color for the text and the caret, on a ground that isn't Blank's.
    pub fn with_ink(mut self, ink: Hsla) -> Self {
        self.ink = Some(ink);
        self
    }

    /// Builder: disables the field: words in `off`, no pointer and not a tab stop.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.focus_handle = self.focus_handle.clone().tab_stop(!disabled);
        self
    }

    /// Builder: Enter sends the text and Shift+Enter makes a new line.
    pub fn submit_on_enter(mut self) -> Self {
        self.submit_on_enter = true;
        self
    }

    /// Builder: Escape leaves the words as they are and tells the holder through
    /// [`LongTextInputEvent::Cancelled`], instead of putting back the text from when the
    /// field got the keyboard.
    pub fn escape_leaves_text(mut self) -> Self {
        self.escape_leaves_text = true;
        self
    }

    /// Builder: a key that finds nothing to do in the field goes on to whoever holds it, such
    /// as Down on the last line, or Enter while there is nothing to send.
    pub fn passes_keys_on(mut self) -> Self {
        self.passes_keys_on = true;
        self
    }

    /// Keeps the words as they are and takes no edits, while still looking like an ordinary
    /// field.
    pub fn set_read_only(&mut self, read_only: bool, window: &Window, cx: &mut Context<Self>) {
        if self.read_only == read_only {
            return;
        }
        self.read_only = read_only;
        if read_only {
            self.blink = None;
            self.caret_on = false;
        } else if self.focus_handle.is_focused(window) {
            self.start_blink(cx);
        }
        cx.notify();
    }

    /// Whether the field takes no edits.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Exactly what is in the field, line breaks included.
    pub fn text(&self) -> &str {
        self.content.as_str()
    }

    /// Whether the field has no text.
    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    /// Replaces the text and puts the caret at the end.
    pub fn set_text(&mut self, text: impl AsRef<str>, cx: &mut Context<Self>) {
        self.keep_caret_on(cx);
        let text = normalize_text(text.as_ref());
        let changed = self.content.as_str() != text;
        self.content = text.into();
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.wrap_side = WrapSide::Earlier;
        self.marked_range = None;
        self.spoken = None;
        self.caret_needs_view = true;
        self.baseline = self.content.clone();
        if changed {
            cx.emit(LongTextInputEvent::Changed);
        }
        cx.notify();
    }

    /// Removes all text.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_text("", cx);
    }

    /// Whether the field holds words that were spoken.
    pub fn has_spoken(&self) -> bool {
        self.spoken.is_some_and(|run| run.end > run.start)
    }

    /// Starts a run of spoken words at the caret. A space is put before the words when
    /// the text before the caret does not end in one.
    pub fn start_spoken(&mut self, cx: &mut Context<Self>) {
        let at = clamp_to_char_boundary(self.content.as_str(), self.cursor_offset());
        self.selected_range = at..at;
        self.selection_reversed = false;
        self.wrap_side = WrapSide::Earlier;
        self.spoken = Some(SpokenRun {
            start: at,
            settled_end: at,
            end: at,
            leading_space: false,
        });
        cx.notify();
    }

    /// Takes the words that just settled and the words that are still not settled. The
    /// settled words are added after those already settled; only the not settled words are
    /// replaced. Both texts are used exactly as given.
    pub fn set_spoken(&mut self, settled: &str, pending: &str, cx: &mut Context<Self>) {
        let settled = normalize_text(settled);
        let pending = normalize_text(pending);
        if self.spoken.is_none() {
            self.start_spoken(cx);
        }
        let Some(mut run) = self.spoken else {
            return;
        };
        let old_text = self.content.clone();
        if run.end == run.start && (!settled.is_empty() || !pending.is_empty()) && run.start > 0 {
            let touches = self.content[..run.start]
                .chars()
                .next_back()
                .is_some_and(|ch| !ch.is_whitespace());
            if touches {
                let at = run.start;
                let mut content = String::with_capacity(self.content.len() + 1);
                content.push_str(&self.content[..at]);
                content.push(' ');
                content.push_str(&self.content[at..]);
                self.content = content.into();
                if self.selected_range.start >= at {
                    self.selected_range.start += 1;
                }
                if self.selected_range.end >= at {
                    self.selected_range.end += 1;
                }
                run.start += 1;
                run.settled_end += 1;
                run.end += 1;
                run.leading_space = true;
            }
        }
        let pending_start = run.settled_end;
        let old_end = run.end;
        let old_pending_len = old_end - pending_start;
        let follows = self.selected_range.is_empty() && self.cursor_offset() == old_end;
        let new_end = pending_start + settled.len() + pending.len();
        let map = |offset: usize| -> usize {
            if offset <= pending_start {
                offset
            } else if offset >= old_end {
                offset - old_pending_len + settled.len() + pending.len()
            } else {
                new_end
            }
        };
        let sel_start = map(self.selected_range.start);
        let sel_end = map(self.selected_range.end);
        let mut content = String::with_capacity(
            self.content.len() - old_pending_len + settled.len() + pending.len(),
        );
        content.push_str(&self.content[..pending_start]);
        content.push_str(&settled);
        content.push_str(&pending);
        content.push_str(&self.content[old_end..]);
        self.content = content.into();
        run.settled_end = pending_start + settled.len();
        run.end = new_end;
        self.spoken = Some(run);
        self.move_marked_range(pending_start, old_end, settled.len() + pending.len());
        if follows {
            self.selected_range = new_end..new_end;
            self.selection_reversed = false;
            self.caret_needs_view = true;
        } else {
            self.selected_range =
                sel_start.min(self.content.len())..sel_end.min(self.content.len());
        }
        if self.content != old_text {
            cx.emit(LongTextInputEvent::Changed);
        }
        cx.notify();
    }

    /// Makes all the spoken words settled, so they are drawn like typed words.
    pub fn end_spoken(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.spoken {
            run.settled_end = run.end;
            cx.notify();
        }
    }

    /// Empties the spoken words so speaking can start over at the same place.
    pub fn clear_spoken(&mut self, cx: &mut Context<Self>) {
        let Some(mut run) = self.spoken else {
            return;
        };
        let old_text = self.content.clone();
        let old_end = run.end;
        let old_len = old_end - run.start;
        let map = |offset: usize| -> usize {
            if offset <= run.start {
                offset
            } else if offset >= old_end {
                offset - old_len
            } else {
                run.start
            }
        };
        let sel_start = map(self.selected_range.start);
        let sel_end = map(self.selected_range.end);
        let mut content = String::with_capacity(self.content.len() - old_len);
        content.push_str(&self.content[..run.start]);
        content.push_str(&self.content[old_end..]);
        self.content = content.into();
        run.settled_end = run.start;
        run.end = run.start;
        self.spoken = Some(run);
        self.move_marked_range(run.start, old_end, 0);
        self.selected_range = sel_start..sel_end;
        if self.cursor_offset() >= run.start {
            self.caret_needs_view = true;
        }
        if self.content != old_text {
            cx.emit(LongTextInputEvent::Changed);
        }
        cx.notify();
    }

    /// Takes the spoken words out of the field, and the space that was put before them.
    pub fn take_spoken(&mut self, cx: &mut Context<Self>) {
        let Some(run) = self.spoken.take() else {
            return;
        };
        let start = if run.leading_space && run.start > 0 {
            run.start - 1
        } else {
            run.start
        };
        let end = run.end;
        let old_text = self.content.clone();
        let len = end - start;
        let map = |offset: usize| -> usize {
            if offset <= start {
                offset
            } else if offset >= end {
                offset - len
            } else {
                start
            }
        };
        let sel_start = map(self.selected_range.start);
        let sel_end = map(self.selected_range.end);
        let mut content = String::with_capacity(self.content.len() - len);
        content.push_str(&self.content[..start]);
        content.push_str(&self.content[end..]);
        self.content = content.into();
        self.move_marked_range(start, end, 0);
        self.selected_range = sel_start.min(self.content.len())..sel_end.min(self.content.len());
        if self.selection_reversed && self.selected_range.is_empty() {
            self.selection_reversed = false;
        }
        if self.cursor_offset() >= start {
            self.caret_needs_view = true;
        }
        if self.content != old_text {
            cx.emit(LongTextInputEvent::Changed);
        }
        cx.notify();
    }

    /// Keeps a composition's marked range in step with a replacement from `start` to
    /// `old_end` with `new_len` bytes, letting it go when it lies in the replaced words.
    fn move_marked_range(&mut self, start: usize, old_end: usize, new_len: usize) {
        let Some(marked) = self.marked_range.take() else {
            return;
        };
        if marked.end <= start {
            self.marked_range = Some(marked);
        } else if marked.start >= old_end {
            let shift = new_len as isize - (old_end - start) as isize;
            let from = (marked.start as isize + shift).max(0) as usize;
            let to = (marked.end as isize + shift).max(0) as usize;
            self.marked_range = Some(from..to);
        }
    }

    /// Moves the spoken words' edges with an edit made to the text, so typed words stay as
    /// they are and later spoken words still go to the end of the run.
    fn adjust_spoken_for_edit(&mut self, range: Range<usize>, new_len: usize) {
        let Some(mut run) = self.spoken else {
            return;
        };
        if range.start == range.end {
            let pos = range.start;
            if pos <= run.start {
                run.start += new_len;
                run.settled_end += new_len;
                run.end += new_len;
            } else if pos <= run.settled_end {
                run.settled_end += new_len;
                run.end += new_len;
            } else if pos < run.end {
                run.settled_end = pos + new_len;
                run.end += new_len;
            }
        } else {
            let delta = new_len as isize - (range.end - range.start) as isize;
            let map = |offset: usize| -> usize {
                if offset <= range.start {
                    offset
                } else if offset >= range.end {
                    (offset as isize + delta).max(0) as usize
                } else {
                    range.start + new_len
                }
            };
            run.start = map(run.start);
            run.settled_end = map(run.settled_end);
            run.end = map(run.end);
        }
        run.start = run.start.min(run.end);
        run.settled_end = run.settled_end.clamp(run.start, run.end);
        self.spoken = Some(run);
    }

    /// Selects all the text.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        self.wrap_side = WrapSide::Earlier;
        self.caret_needs_view = true;
        cx.notify();
    }

    /// Types text where the caret is, keeping its line breaks.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    /// Puts `before` and `after` around what is selected, or around the caret, and the caret
    /// behind both.
    pub fn surround(
        &mut self,
        before: &str,
        after: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = &self.content[self.selected_range.clone()];
        let text = format!("{before}{selected}{after}");
        self.replace_text_in_range(None, &text, window, cx);
    }

    /// Types what the clipboard holds where the caret is.
    pub fn paste_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    /// The text to shape on screen: tabs become spaces, so byte offsets stay the same.
    fn display_text(&self) -> SharedString {
        if self
            .content
            .bytes()
            .any(|byte| matches!(byte, b'\r' | b'\t'))
        {
            self.content
                .chars()
                .map(|ch| match ch {
                    '\r' | '\t' => ' ',
                    _ => ch,
                })
                .collect::<String>()
                .into()
        } else {
            self.content.clone()
        }
    }

    /// The text the hidden sizer shapes to give the box its height.
    fn sizer_text(&self) -> SharedString {
        if self.content.is_empty() {
            if self.placeholder.is_empty() {
                "\u{200b}".into()
            } else {
                self.placeholder.clone()
            }
        } else {
            let mut text = self.display_text().to_string();
            if text.ends_with('\n') {
                text.push('\u{200b}');
            }
            text.into()
        }
    }

    /// Shows the caret and starts its blinking from the beginning.
    fn start_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_on = true;
        self.blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK).await;
                let still_here = this.update(cx, |this, cx| {
                    this.caret_on = !this.caret_on;
                    cx.notify();
                });
                if still_here.is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    /// Stops the blinking and leaves the caret on, for when the keyboard comes back.
    fn stop_blink(&mut self, cx: &mut Context<Self>) {
        self.blink = None;
        self.caret_on = true;
        cx.notify();
    }

    /// Keeps the caret on while it is moved or typed at: the blinking starts over.
    fn keep_caret_on(&mut self, cx: &mut Context<Self>) {
        if self.blink.is_some() {
            self.start_blink(cx);
        }
    }

    /// The shaped lines while they still match the content.
    fn current_lines(&self) -> Option<&[WrappedLine]> {
        if self.content.is_empty() {
            return None;
        }
        let text = self.display_text();
        if self.last_shaped.as_ref().map(|shown| shown.as_ref()) != Some(text.as_ref()) {
            return None;
        }
        self.last_lines.as_deref()
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let offset = self.previous_boundary(self.cursor_offset());
            self.move_to(offset, WrapSide::Later, window, cx);
        } else {
            self.move_to(self.selected_range.start, WrapSide::Later, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let offset = self.next_boundary(self.selected_range.end);
            self.move_to(offset, WrapSide::Earlier, window, cx);
        } else {
            self.move_to(self.selected_range.end, WrapSide::Earlier, window, cx)
        }
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        let offset = previous_word_offset(self.content.as_str(), self.cursor_offset());
        self.move_to(offset, WrapSide::Later, window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        let offset = next_word_offset(self.content.as_str(), self.cursor_offset());
        self.move_to(offset, WrapSide::Earlier, window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = previous_word_offset(self.content.as_str(), self.cursor_offset());
        self.select_to(offset, WrapSide::Later, window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = next_word_offset(self.content.as_str(), self.cursor_offset());
        self.select_to(offset, WrapSide::Earlier, window, cx);
    }

    fn delete_word_back(
        &mut self,
        _: &DeleteWordBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            let end = self.cursor_offset();
            let start = previous_word_offset(self.content.as_str(), end);
            if start == end {
                window.play_system_bell();
                return;
            }
            self.selected_range = start..end;
            self.selection_reversed = false;
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn logical_home(&mut self, _: &LogicalHome, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.row_start_at_cursor();
        self.move_to(offset, WrapSide::Later, window, cx);
    }

    fn logical_end(&mut self, _: &LogicalEnd, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.row_end_at_cursor();
        self.move_to(offset, WrapSide::Earlier, window, cx);
    }

    fn select_logical_home(
        &mut self,
        _: &SelectLogicalHome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = self.row_start_at_cursor();
        self.select_to(offset, WrapSide::Later, window, cx);
    }

    fn select_logical_end(
        &mut self,
        _: &SelectLogicalEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = self.row_end_at_cursor();
        self.select_to(offset, WrapSide::Earlier, window, cx);
    }

    fn text_home(&mut self, _: &TextHome, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, WrapSide::Later, window, cx);
    }

    fn text_end(&mut self, _: &TextEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), WrapSide::Earlier, window, cx);
    }

    fn select_text_home(
        &mut self,
        _: &SelectTextHome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(0, WrapSide::Later, window, cx);
    }

    fn select_text_end(&mut self, _: &SelectTextEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.content.len(), WrapSide::Earlier, window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.previous_boundary(self.cursor_offset());
        self.select_to(offset, WrapSide::Later, window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.next_boundary(self.cursor_offset());
        self.select_to(offset, WrapSide::Earlier, window, cx);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1, false, window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1, false, window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1, true, window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1, true, window, cx);
    }

    /// Hands a key on while the field is empty, when it does that. Returns whether it did.
    fn hands_on_when_empty(&self, cx: &mut Context<Self>) -> bool {
        let hands_on = self.passes_keys_on && self.content.is_empty();
        if hands_on {
            cx.propagate();
        }
        hands_on
    }

    fn page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hands_on_when_empty(cx) {
            self.move_pages(-1, window, cx);
        }
    }

    fn page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hands_on_when_empty(cx) {
            self.move_pages(1, window, cx);
        }
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        if self.hands_on_when_empty(cx) {
            return;
        }
        let offset = self.row_start_at_cursor();
        self.move_to(offset, WrapSide::Later, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        if self.hands_on_when_empty(cx) {
            return;
        }
        let offset = self.row_end_at_cursor();
        self.move_to(offset, WrapSide::Earlier, window, cx);
    }

    fn select_home(&mut self, _: &SelectHome, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.row_start_at_cursor();
        self.select_to(offset, WrapSide::Later, window, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.row_end_at_cursor();
        self.select_to(offset, WrapSide::Earlier, window, cx);
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if self.submit_on_enter && !window.modifiers().shift {
            if self.passes_keys_on && self.content.trim().is_empty() {
                cx.propagate();
                return;
            }
            cx.emit(LongTextInputEvent::Submitted(self.content.to_string()));
            return;
        }
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn submit(&mut self, _: &Submit, _window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        cx.emit(LongTextInputEvent::Submitted(self.content.to_string()));
    }

    fn escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        self.keep_caret_on(cx);
        if self.escape_leaves_text {
            cx.emit(LongTextInputEvent::Cancelled);
            cx.notify();
            return;
        }
        if self
            .spoken
            .is_some_and(|run| run.end > run.settled_end || run.end == run.start)
        {
            self.take_spoken(cx);
            cx.emit(LongTextInputEvent::Cancelled);
            cx.notify();
            return;
        }
        let changed = self.content != self.baseline;
        if changed {
            self.content = self.baseline.clone();
            let end = self.content.len();
            self.selected_range = end..end;
            self.selection_reversed = false;
            self.wrap_side = WrapSide::Earlier;
            self.marked_range = None;
            self.caret_needs_view = true;
            window.notify_text_input_changed(&self.focus_handle);
        }
        cx.emit(LongTextInputEvent::Cancelled);
        cx.notify();
    }

    fn on_select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
        window.notify_text_selection_changed(&self.focus_handle);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, WrapSide::Later, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let side = self.wrap_side;
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, WrapSide::Earlier, window, cx);
            self.wrap_side = side;
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_clipboard(window, cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled || self.read_only {
            return;
        }
        window.focus(&self.focus_handle, cx);
        window.request_virtual_keyboard();
        self.keep_caret_on(cx);

        if event.click_count >= 2 {
            self.is_selecting = false;
            let (index, _) = self.index_for_mouse_position(event.position);
            self.selected_range = word_range_at(self.content.as_str(), index);
            self.selection_reversed = false;
            self.wrap_side = WrapSide::Earlier;
            self.caret_needs_view = true;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
            return;
        }
        self.is_selecting = true;

        let (index, side) = self.index_for_mouse_position(event.position);
        if event.modifiers.shift {
            self.select_to(index, side, window, cx);
        } else {
            self.move_to(index, side, window, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let (index, side) = self.index_for_mouse_position(event.position);
            self.select_to(index, side, window, cx);
        }
    }

    /// Moves the caret one visual line up or down, keeping its x where it can, or extends
    /// the selection there.
    fn move_vertical(
        &mut self,
        delta: isize,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = self.cursor_offset();
        let target = if let Some(lines) = self.current_lines() {
            let text = self.display_text();
            vertical_offset(lines, text.as_ref(), offset, self.wrap_side, delta)
        } else {
            logical_vertical_offset(self.content.as_str(), offset, delta)
                .map(|offset| (offset, WrapSide::Earlier))
        };
        let Some((target, side)) = target else {
            if self.passes_keys_on && !select {
                cx.propagate();
            }
            return;
        };
        if select {
            self.select_to(target, side, window, cx);
        } else {
            self.move_to(target, side, window, cx);
        }
    }

    fn move_to(
        &mut self,
        offset: usize,
        side: WrapSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_caret_on(cx);
        let offset = clamp_to_char_boundary(self.content.as_str(), offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.wrap_side = side;
        self.caret_needs_view = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    /// The lines the box shows at its current height.
    fn visible_lines(&self) -> isize {
        self.last_bounds
            .map(|bounds| ((bounds.size.height / px(self.line_height)).round() as isize).max(1))
            .unwrap_or(self.max_lines as isize)
            .max(1)
    }

    /// The furthest the text can scroll inside the box.
    fn max_scroll(&self) -> Pixels {
        let Some(lines) = self.current_lines() else {
            return px(0.0);
        };
        let text = self.display_text();
        let rows = total_rows(lines, text.as_ref());
        let Some(bounds) = self.last_bounds else {
            return px(0.0);
        };
        let total_height = px(rows as f32 * self.line_height);
        (total_height - bounds.size.height).max(px(0.0))
    }

    /// The start of the visual row holding the caret, as wrapped on screen.
    fn row_start_at_cursor(&self) -> usize {
        let cursor = self.cursor_offset();
        self.visual_row_offset(cursor, self.wrap_side, false)
            .unwrap_or_else(|| line_start(self.content.as_str(), cursor))
    }

    /// The end of the visual row holding the caret, as wrapped on screen.
    fn row_end_at_cursor(&self) -> usize {
        let cursor = self.cursor_offset();
        self.visual_row_offset(cursor, self.wrap_side, true)
            .unwrap_or_else(|| line_end(self.content.as_str(), cursor))
    }

    /// The start or end of the visual row the offset sits on, as wrapped on screen.
    fn visual_row_offset(&self, offset: usize, side: WrapSide, to_end: bool) -> Option<usize> {
        let lines = self.current_lines()?;
        let text = self.display_text();
        let place = caret_place(lines, text.as_ref(), offset, side)?;
        let row = locate_row(lines, text.as_ref(), place.row)?;
        Some(if to_end {
            row.para_start + row.row_end
        } else {
            row.para_start + row.row_start
        })
    }

    /// Moves the caret by one box of lines up or down.
    fn move_pages(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.visible_lines();
        let offset = self.cursor_offset();
        let target = if let Some(lines) = self.current_lines() {
            let text = self.display_text();
            vertical_offset_clamped(
                lines,
                text.as_ref(),
                offset,
                self.wrap_side,
                direction * rows,
            )
        } else {
            let text = self.content.as_str();
            let mut target = offset;
            for _ in 0..rows {
                match logical_vertical_offset(text, target, direction) {
                    Some(next) => target = next,
                    None => break,
                }
            }
            Some((target, WrapSide::Earlier))
        };
        if let Some((target, side)) = target {
            self.move_to(target, side, window, cx);
        }
    }

    /// Scrolls the text with the wheel or trackpad, with or without the keyboard. A turn
    /// the field cannot use goes on to what is behind it.
    fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(self.line_height)).y;
        if delta == px(0.0) {
            return;
        }
        let max_scroll = self.max_scroll();
        if max_scroll <= px(0.0) {
            return;
        }
        let next = (self.scroll_offset - delta).clamp(px(0.0), max_scroll);
        if next == self.scroll_offset {
            return;
        }
        self.scroll_offset = next;
        cx.notify();
        cx.stop_propagation();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn select_to(
        &mut self,
        offset: usize,
        side: WrapSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_caret_on(cx);
        let offset = clamp_to_char_boundary(self.content.as_str(), offset);
        self.caret_needs_view = true;
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.wrap_side = side;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> (usize, WrapSide) {
        if self.content.is_empty() {
            return (0, WrapSide::Earlier);
        }
        let (Some(lines), Some(bounds)) = (self.current_lines(), self.last_bounds.as_ref()) else {
            return (self.content.len(), WrapSide::Earlier);
        };
        let text = self.display_text();
        let x = position.x - bounds.left();
        let y = position.y - bounds.top() + self.scroll_offset;
        offset_for_point(lines, text.as_ref(), x, y, self.line_height)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }
}

impl EntityInputHandler for LongTextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_caret_on(cx);
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        self.wrap_side = WrapSide::Earlier;
        self.caret_needs_view = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled || self.read_only {
            return;
        }
        self.keep_caret_on(cx);
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = normalize_text(new_text);
        let new_text = match self.max_length {
            Some(max) => fitting(&self.content, &range, &new_text, max).to_string(),
            None => new_text,
        };

        let new_content =
            self.content[0..range.start].to_owned() + &new_text + &self.content[range.end..];
        let changed = new_content != self.content.as_str();
        let side = if new_text.is_empty() {
            self.wrap_side
        } else {
            WrapSide::Earlier
        };
        self.content = new_content.into();
        self.adjust_spoken_for_edit(range.clone(), new_text.len());
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.wrap_side = side;
        self.marked_range.take();
        self.caret_needs_view = true;
        if changed {
            cx.emit(LongTextInputEvent::Changed);
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled || self.read_only {
            return;
        }
        self.keep_caret_on(cx);
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = normalize_text(new_text);

        let new_content =
            self.content[0..range.start].to_owned() + &new_text + &self.content[range.end..];
        let changed = new_content != self.content.as_str();
        self.content = new_content.into();
        self.adjust_spoken_for_edit(range.clone(), new_text.len());
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        if !new_text.is_empty() {
            self.wrap_side = WrapSide::Earlier;
        }
        self.caret_needs_view = true;

        if changed {
            cx.emit(LongTextInputEvent::Changed);
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        if self.content.is_empty() {
            return Some(Bounds::new(
                point(bounds.left(), bounds.top()),
                size(px(1.0), px(self.line_height)),
            ));
        }
        let lines = self.current_lines()?;
        let text = self.display_text();
        let start = caret_place(lines, text.as_ref(), range.start, WrapSide::Later)?;
        let end = caret_place(lines, text.as_ref(), range.end, WrapSide::Earlier)?;
        let top = bounds.top() + px(start.row as f32 * self.line_height) - self.scroll_offset;
        let bottom =
            bounds.top() + px((end.row as f32 + 1.0) * self.line_height) - self.scroll_offset;
        let left = bounds.left() + start.x;
        let right = if end.row == start.row {
            bounds.left() + end.x
        } else {
            bounds.right()
        };
        Some(Bounds::from_corners(point(left, top), point(right, bottom)))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        if self.content.is_empty() {
            return Some(0);
        }
        let (byte, _) = self.index_for_mouse_position(point);
        Some(self.offset_to_utf16(byte))
    }
}

struct LongTextElement {
    input: Entity<LongTextInput>,
}

struct PrepaintState {
    lines: Vec<WrappedLine>,
    selection: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
    bounds: Bounds<Pixels>,
    scroll_offset: Pixels,
    shaped_text: SharedString,
}

impl Element for LongTextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let line_height = self.input.read(cx).line_height;
        let (
            content,
            selected_range,
            cursor_offset,
            wrap_side,
            marked_range,
            placeholder,
            disabled,
            read_only,
            old_scroll,
            caret_needs_view,
            spoken_pending,
            own_ink,
        ) = {
            let input = self.input.read(cx);
            (
                input.content.clone(),
                input.selected_range.clone(),
                input.cursor_offset(),
                input.wrap_side,
                input.marked_range.clone(),
                input.placeholder.clone(),
                input.disabled,
                input.read_only,
                input.scroll_offset,
                input.caret_needs_view,
                input.spoken.and_then(|run| {
                    (run.settled_end < run.end).then_some(run.settled_end..run.end)
                }),
                input.ink,
            )
        };
        let style = window.text_style();
        let colors = cx.theme().colors;

        let own_ink = own_ink.unwrap_or(colors.ink);
        let ink = if disabled { colors.off } else { own_ink };
        let soft = if disabled { colors.off } else { colors.soft };
        let (shaped_text, text_color) = if content.is_empty() {
            (placeholder, if disabled { colors.off } else { colors.hint })
        } else {
            (self.input.read(cx).display_text(), ink)
        };

        let base_run = TextRun {
            len: 0,
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let mut runs = Vec::new();
        if !content.is_empty() {
            let len = shaped_text.len();
            let mut cuts = vec![0usize, len];
            if let Some(marked) = &marked_range {
                cuts.push(marked.start.min(len));
                cuts.push(marked.end.min(len));
            }
            if let Some(pending) = &spoken_pending {
                cuts.push(pending.start.min(len));
                cuts.push(pending.end.min(len));
            }
            cuts.sort_unstable();
            cuts.dedup();
            for pair in cuts.windows(2) {
                let start = pair[0];
                let end = pair[1];
                if end <= start {
                    continue;
                }
                let is_soft = spoken_pending
                    .as_ref()
                    .is_some_and(|pending| start >= pending.start && end <= pending.end);
                let is_marked = marked_range
                    .as_ref()
                    .is_some_and(|marked| start >= marked.start && end <= marked.end);
                runs.push(TextRun {
                    len: end - start,
                    color: if is_soft { soft } else { ink },
                    underline: is_marked.then_some(UnderlineStyle {
                        color: Some(ink),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..base_run.clone()
                });
            }
        } else {
            runs.push(TextRun {
                len: shaped_text.len(),
                ..base_run
            });
        }

        let font_size = style.font_size.to_pixels(window.rem_size());
        let lines: Vec<WrappedLine> = window
            .text_system()
            .shape_text(
                shaped_text.clone(),
                font_size,
                &runs,
                Some(bounds.size.width),
                None,
            )
            .map(|lines| lines.into_iter().collect())
            .unwrap_or_default();

        let total_rows: usize = lines
            .iter()
            .map(|line| line.wrap_boundaries().len() + 1)
            .sum();
        let total_height = px(total_rows as f32 * line_height);
        let max_scroll = (total_height - bounds.size.height).max(px(0.0));

        let mut scroll_offset = old_scroll;
        if caret_needs_view
            && !content.is_empty()
            && let Some(place) = caret_place(&lines, shaped_text.as_ref(), cursor_offset, wrap_side)
        {
            let top = px(place.row as f32 * line_height);
            let bottom = top + px(line_height);
            if top < scroll_offset {
                scroll_offset = top;
            } else if bottom > scroll_offset + bounds.size.height {
                scroll_offset = bottom - bounds.size.height;
            }
        }
        scroll_offset = scroll_offset.max(px(0.0)).min(max_scroll);
        if caret_needs_view || (scroll_offset - old_scroll).abs() > px(0.01) {
            self.input.update(cx, |input, _cx| {
                input.scroll_offset = scroll_offset;
                input.caret_needs_view = false;
            });
        }

        let mut selection = Vec::new();
        if !content.is_empty() && !selected_range.is_empty() {
            let text = shaped_text.as_ref();
            let paras = paragraph_ranges(text);
            if paras.len() == lines.len() {
                let mut base_row = 0usize;
                for (p, (para_start, para_len)) in paras.iter().enumerate() {
                    let line = &lines[p];
                    let starts = row_starts(line);
                    for (local_row, row_start) in starts.iter().enumerate() {
                        let row_end = starts.get(local_row + 1).copied().unwrap_or(*para_len);
                        let row_lo = para_start + row_start;
                        let row_hi = para_start + row_end;
                        let lo = selected_range.start.max(row_lo);
                        let hi = selected_range.end.min(row_hi);
                        if lo < hi {
                            let x1 = x_in_row(line, *row_start, lo - para_start);
                            let x2 = x_in_row(line, *row_start, hi - para_start);
                            let top = bounds.top()
                                + px((base_row + local_row) as f32 * line_height)
                                - scroll_offset;
                            selection.push(fill(
                                Bounds::from_corners(
                                    point(bounds.left() + x1, top),
                                    point(bounds.left() + x2, top + px(line_height)),
                                ),
                                colors.pick,
                            ));
                        }
                    }
                    base_row += starts.len();
                }
            }
        }

        let mut cursor = None;
        if read_only {
            cursor = None;
        } else if content.is_empty() {
            cursor = Some(fill(
                Bounds::new(
                    point(bounds.left(), bounds.top() + px(1.0)),
                    size(px(1.0), px(line_height - 2.0)),
                ),
                own_ink,
            ));
        } else if selected_range.is_empty()
            && let Some(place) = caret_place(&lines, shaped_text.as_ref(), cursor_offset, wrap_side)
        {
            let top = bounds.top() + px(place.row as f32 * line_height) - scroll_offset;
            cursor = Some(fill(
                Bounds::new(
                    point(bounds.left() + place.x, top + px(1.0)),
                    size(px(1.0), px(line_height - 2.0)),
                ),
                own_ink,
            ));
        }

        PrepaintState {
            lines,
            selection,
            cursor,
            bounds,
            scroll_offset,
            shaped_text,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let line_height = self.input.read(cx).line_height;
        let (focus_handle, caret_on, read_only) = {
            let input = self.input.read(cx);
            (input.focus_handle.clone(), input.caret_on, input.read_only)
        };
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let cursor = if caret_on && !read_only && focus_handle.is_focused(window) {
            prepaint.cursor.take()
        } else {
            None
        };
        let selection = std::mem::take(&mut prepaint.selection);
        let scroll_offset = prepaint.scroll_offset;
        let shaped_text = prepaint.shaped_text.clone();
        let lines = std::mem::take(&mut prepaint.lines);
        let bounds = prepaint.bounds;

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in selection {
                window.paint_quad(quad);
            }
            let mut y = bounds.top() - scroll_offset;
            for line in &lines {
                line.paint(
                    point(bounds.left(), y),
                    px(line_height),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .unwrap();
                y += px((line.wrap_boundaries().len() + 1) as f32 * line_height);
            }
            if let Some(cursor) = cursor {
                window.paint_quad(cursor);
            }
        });

        self.input.update(cx, |input, _cx| {
            input.last_lines = Some(lines);
            input.last_shaped = Some(shaped_text);
            input.last_bounds = Some(bounds);
        });
    }
}

impl Render for LongTextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window) && !self.disabled;
        let max_lines = self.max_lines.max(1);
        let line_height = self.line_height;
        let sizer_text = self.sizer_text();
        let entity = cx.entity_id();

        let frame = match self.unboxed {
            Some(min_height) => div()
                .flex()
                .w_full()
                .min_h(min_height)
                .overflow_hidden()
                .text_body(),
            None => field_frame(cx, focused, self.disabled).py(px(5.0)),
        };
        let mut root = frame
            .id(("long-text", entity))
            .flex_col()
            .items_start()
            .track_focus(&self.focus_handle)
            .key_context("LongTextInput")
            .on_scroll(cx.listener(Self::on_scroll))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::delete_word_back))
            .on_action(cx.listener(Self::logical_home))
            .on_action(cx.listener(Self::logical_end))
            .on_action(cx.listener(Self::select_logical_home))
            .on_action(cx.listener(Self::select_logical_end))
            .on_action(cx.listener(Self::text_home))
            .on_action(cx.listener(Self::text_end))
            .on_action(cx.listener(Self::select_text_home))
            .on_action(cx.listener(Self::select_text_end))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy));
        if !self.disabled {
            root = root
                .cursor(CursorStyle::IBeam)
                .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
                .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
                .on_mouse_move(cx.listener(Self::on_mouse_move));
        }

        root.child(
            div()
                .relative()
                .w_full()
                .min_w_0()
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .max_h(px(max_lines as f32 * line_height))
                        .line_height(px(line_height))
                        .overflow_hidden()
                        .opacity(0.0)
                        .child(sizer_text),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .bottom(px(0.0))
                        .child(LongTextElement { input: cx.entity() }),
                ),
        )
    }
}

impl Focusable for LongTextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<LongTextInputEvent> for LongTextInput {}

/// Makes line breaks the same everywhere: `\r\n` and `\r` become `\n`.
fn normalize_text(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_string()
    }
}

/// The start offset and length of each paragraph, split on `\n`.
fn paragraph_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0usize;
    for (index, _) in text.match_indices('\n') {
        ranges.push((start, index - start));
        start = index + 1;
    }
    ranges.push((start, text.len() - start));
    ranges
}

/// The byte offsets within one paragraph at which its visual lines start.
fn row_starts(line: &WrappedLine) -> Vec<usize> {
    let len = line.len();
    let mut starts = vec![0usize];
    let runs = line.runs();
    for boundary in line.wrap_boundaries() {
        if let Some(run) = runs.get(boundary.run_ix)
            && let Some(glyph) = run.glyphs.get(boundary.glyph_ix)
        {
            let index = glyph.index.min(len);
            if index > *starts.last().unwrap() && index < len {
                starts.push(index);
            }
        }
    }
    starts
}

/// Where a byte offset sits on screen: its visual row and its x in that row.
struct CaretPlace {
    row: usize,
    x: Pixels,
}

/// The wrapped row inside one paragraph that holds `local` on `side` of a wrap boundary.
fn row_for_offset(starts: &[usize], local: usize, side: WrapSide) -> usize {
    if local == 0 {
        return 0;
    }
    if let Some(row) = starts.iter().position(|start| *start == local) {
        return match side {
            WrapSide::Earlier if row > 0 => row - 1,
            _ => row,
        };
    }
    starts.iter().rposition(|start| *start < local).unwrap_or(0)
}

fn caret_place(
    lines: &[WrappedLine],
    text: &str,
    offset: usize,
    side: WrapSide,
) -> Option<CaretPlace> {
    let paras = paragraph_ranges(text);
    if paras.len() != lines.len() {
        return None;
    }
    let mut base = 0usize;
    for (p, (start, len)) in paras.iter().enumerate() {
        let end = start + len;
        if offset <= end || p == paras.len() - 1 {
            let local = offset.saturating_sub(*start).min(*len);
            let starts = row_starts(&lines[p]);
            let local_row = row_for_offset(&starts, local, side);
            let row_start = starts[local_row];
            let base_x = lines[p].unwrapped_layout.x_for_index(row_start);
            let x = (lines[p].unwrapped_layout.x_for_index(local) - base_x).max(px(0.0));
            return Some(CaretPlace {
                row: base + local_row,
                x,
            });
        }
        base += row_starts(&lines[p]).len();
    }
    None
}

fn total_rows(lines: &[WrappedLine], text: &str) -> usize {
    let paras = paragraph_ranges(text);
    if paras.len() != lines.len() {
        return 0;
    }
    lines.iter().map(|line| row_starts(line).len()).sum()
}

struct RowPlace {
    para: usize,
    local_row: usize,
    para_start: usize,
    row_start: usize,
    row_end: usize,
}

fn locate_row(lines: &[WrappedLine], text: &str, row: usize) -> Option<RowPlace> {
    let paras = paragraph_ranges(text);
    if paras.len() != lines.len() {
        return None;
    }
    let mut base = 0usize;
    for (p, (para_start, para_len)) in paras.into_iter().enumerate() {
        let starts = row_starts(&lines[p]);
        if row < base + starts.len() {
            let local_row = row - base;
            let row_start = starts[local_row];
            let row_end = starts.get(local_row + 1).copied().unwrap_or(para_len);
            return Some(RowPlace {
                para: p,
                local_row,
                para_start,
                row_start,
                row_end,
            });
        }
        base += starts.len();
    }
    None
}

fn x_in_row(line: &WrappedLine, row_start: usize, local_index: usize) -> Pixels {
    let base_x = line.unwrapped_layout.x_for_index(row_start);
    (line.unwrapped_layout.x_for_index(local_index) - base_x).max(px(0.0))
}

fn offset_for_point(
    lines: &[WrappedLine],
    text: &str,
    x: Pixels,
    y: Pixels,
    line_height: f32,
) -> (usize, WrapSide) {
    let total = total_rows(lines, text);
    if total == 0 {
        return (0, WrapSide::Earlier);
    }
    let row = ((y / px(line_height)) as isize).clamp(0, total as isize - 1) as usize;
    let Some(place) = locate_row(lines, text, row) else {
        return (0, WrapSide::Earlier);
    };
    let line = &lines[place.para];
    let local_pos = point(x.max(px(0.0)), px(place.local_row as f32 * line_height));
    let local = match line.index_for_position(local_pos, px(line_height)) {
        Ok(index) | Err(index) => index,
    };
    let local = local.clamp(place.row_start, place.row_end);
    let offset = place.para_start + local;
    let side = row_side(&place, local);
    (clamp_to_char_boundary(text, offset), side)
}

/// Which side of a wrap boundary a place inside `place` at `local` takes.
fn row_side(place: &RowPlace, local: usize) -> WrapSide {
    if place.local_row > 0 && local == place.row_start {
        WrapSide::Later
    } else {
        WrapSide::Earlier
    }
}

fn vertical_offset(
    lines: &[WrappedLine],
    text: &str,
    offset: usize,
    side: WrapSide,
    delta: isize,
) -> Option<(usize, WrapSide)> {
    vertical_offset_by(lines, text, offset, side, delta, false)
}

fn vertical_offset_clamped(
    lines: &[WrappedLine],
    text: &str,
    offset: usize,
    side: WrapSide,
    delta: isize,
) -> Option<(usize, WrapSide)> {
    vertical_offset_by(lines, text, offset, side, delta, true)
}

fn vertical_offset_by(
    lines: &[WrappedLine],
    text: &str,
    offset: usize,
    side: WrapSide,
    delta: isize,
    clamp_edges: bool,
) -> Option<(usize, WrapSide)> {
    let caret = caret_place(lines, text, offset, side)?;
    let total = total_rows(lines, text);
    if total == 0 {
        return None;
    }
    let target = caret.row as isize + delta;
    let target = if clamp_edges {
        target.clamp(0, total as isize - 1) as usize
    } else {
        if target < 0 || target >= total as isize {
            return None;
        }
        target as usize
    };
    let place = locate_row(lines, text, target)?;
    let line = &lines[place.para];
    let local_pos = point(caret.x, px(place.local_row as f32 * LINE_HEIGHT));
    let local = match line.index_for_position(local_pos, px(LINE_HEIGHT)) {
        Ok(index) | Err(index) => index,
    };
    let local = local.clamp(place.row_start, place.row_end);
    let offset = clamp_to_char_boundary(text, place.para_start + local);
    let side = row_side(&place, local);
    Some((offset, side))
}

fn logical_vertical_offset(text: &str, offset: usize, delta: isize) -> Option<usize> {
    let start = line_start(text, offset);
    if delta < 0 {
        if start == 0 {
            None
        } else {
            Some(line_start(text, start - 1))
        }
    } else {
        let end = line_end(text, offset);
        if end >= text.len() {
            None
        } else {
            Some(end + 1)
        }
    }
}

/// The byte offset of the start of the logical line holding `offset`.
fn line_start(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0)
}

/// The byte offset of the end of the logical line holding `offset`.
fn line_end(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    text[offset..]
        .find('\n')
        .map(|index| offset + index)
        .unwrap_or(text.len())
}

fn clamp_to_char_boundary(text: &str, mut offset: usize) -> usize {
    offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// The kind of character a word movement groups by.
fn char_class(ch: char) -> u8 {
    if ch.is_alphanumeric() || ch == '_' {
        1
    } else if ch.is_whitespace() {
        0
    } else {
        2
    }
}

/// The byte offset of the start of the word before `offset`.
fn previous_word_offset(text: &str, offset: usize) -> usize {
    let mut pos = clamp_to_char_boundary(text, offset);
    while pos > 0 {
        let ch = text[..pos].chars().next_back().unwrap();
        if !ch.is_whitespace() {
            break;
        }
        pos -= ch.len_utf8();
    }
    if pos == 0 {
        return 0;
    }
    let class = char_class(text[..pos].chars().next_back().unwrap());
    while pos > 0 {
        let ch = text[..pos].chars().next_back().unwrap();
        if char_class(ch) != class {
            break;
        }
        pos -= ch.len_utf8();
    }
    pos
}

/// The byte offset of the end of the word after `offset`.
fn next_word_offset(text: &str, offset: usize) -> usize {
    let mut pos = clamp_to_char_boundary(text, offset);
    while pos < text.len() {
        let ch = text[pos..].chars().next().unwrap();
        if !ch.is_whitespace() {
            break;
        }
        pos += ch.len_utf8();
    }
    if pos >= text.len() {
        return text.len();
    }
    let class = char_class(text[pos..].chars().next().unwrap());
    while pos < text.len() {
        let ch = text[pos..].chars().next().unwrap();
        if char_class(ch) != class {
            break;
        }
        pos += ch.len_utf8();
    }
    pos
}

/// The range of the word under `offset`.
fn word_range_at(text: &str, offset: usize) -> Range<usize> {
    let offset = clamp_to_char_boundary(text, offset);
    let mut index = offset;
    let mut class = None;
    if index < text.len() {
        let ch = text[index..].chars().next().unwrap();
        if !ch.is_whitespace() {
            class = Some(char_class(ch));
        }
    }
    if class.is_none() && index > 0 {
        let ch = text[..index].chars().next_back().unwrap();
        if !ch.is_whitespace() {
            index -= ch.len_utf8();
            class = Some(char_class(ch));
        }
    }
    let Some(class) = class else {
        let mut start = index;
        while start > 0 {
            let ch = text[..start].chars().next_back().unwrap();
            if !ch.is_whitespace() {
                break;
            }
            start -= ch.len_utf8();
        }
        let mut end = index;
        while end < text.len() {
            let ch = text[end..].chars().next().unwrap();
            if !ch.is_whitespace() {
                break;
            }
            end += ch.len_utf8();
        }
        return start..end;
    };
    let mut start = index;
    while start > 0 {
        let ch = text[..start].chars().next_back().unwrap();
        if char_class(ch) != class {
            break;
        }
        start -= ch.len_utf8();
    }
    let mut end = index;
    while end < text.len() {
        let ch = text[end..].chars().next().unwrap();
        if char_class(ch) != class {
            break;
        }
        end += ch.len_utf8();
    }
    start..end
}

/// Registers the multi-line field's key bindings (key context "LongTextInput"). Call once
/// at start-up.
pub(crate) fn bind_long_text_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("LongTextInput")),
        KeyBinding::new("delete", Delete, Some("LongTextInput")),
        KeyBinding::new("left", Left, Some("LongTextInput")),
        KeyBinding::new("right", Right, Some("LongTextInput")),
        KeyBinding::new("alt-left", WordLeft, Some("LongTextInput")),
        KeyBinding::new("alt-right", WordRight, Some("LongTextInput")),
        KeyBinding::new("alt-shift-left", SelectWordLeft, Some("LongTextInput")),
        KeyBinding::new("alt-shift-right", SelectWordRight, Some("LongTextInput")),
        KeyBinding::new("alt-backspace", DeleteWordBack, Some("LongTextInput")),
        KeyBinding::new("cmd-left", LogicalHome, Some("LongTextInput")),
        KeyBinding::new("cmd-right", LogicalEnd, Some("LongTextInput")),
        KeyBinding::new("cmd-shift-left", SelectLogicalHome, Some("LongTextInput")),
        KeyBinding::new("cmd-shift-right", SelectLogicalEnd, Some("LongTextInput")),
        KeyBinding::new("cmd-up", TextHome, Some("LongTextInput")),
        KeyBinding::new("cmd-down", TextEnd, Some("LongTextInput")),
        KeyBinding::new("cmd-shift-up", SelectTextHome, Some("LongTextInput")),
        KeyBinding::new("cmd-shift-down", SelectTextEnd, Some("LongTextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("LongTextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("LongTextInput")),
        KeyBinding::new("up", Up, Some("LongTextInput")),
        KeyBinding::new("down", Down, Some("LongTextInput")),
        KeyBinding::new("shift-up", SelectUp, Some("LongTextInput")),
        KeyBinding::new("shift-down", SelectDown, Some("LongTextInput")),
        KeyBinding::new("pageup", PageUp, Some("LongTextInput")),
        KeyBinding::new("pagedown", PageDown, Some("LongTextInput")),
        KeyBinding::new("home", Home, Some("LongTextInput")),
        KeyBinding::new("end", End, Some("LongTextInput")),
        KeyBinding::new("shift-home", SelectHome, Some("LongTextInput")),
        KeyBinding::new("shift-end", SelectEnd, Some("LongTextInput")),
        KeyBinding::new("enter", Enter, Some("LongTextInput")),
        KeyBinding::new("shift-enter", Enter, Some("LongTextInput")),
        KeyBinding::new("cmd-enter", Submit, Some("LongTextInput")),
        KeyBinding::new("escape", Escape, Some("LongTextInput")),
        KeyBinding::new("cmd-a", SelectAll, Some("LongTextInput")),
        KeyBinding::new("cmd-v", Paste, Some("LongTextInput")),
        KeyBinding::new("cmd-c", Copy, Some("LongTextInput")),
        KeyBinding::new("cmd-x", Cut, Some("LongTextInput")),
        KeyBinding::new(
            "ctrl-cmd-space",
            ShowCharacterPalette,
            Some("LongTextInput"),
        ),
    ]);

    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("LongTextInput")),
        KeyBinding::new("delete", Delete, Some("LongTextInput")),
        KeyBinding::new("left", Left, Some("LongTextInput")),
        KeyBinding::new("right", Right, Some("LongTextInput")),
        KeyBinding::new("ctrl-left", WordLeft, Some("LongTextInput")),
        KeyBinding::new("ctrl-right", WordRight, Some("LongTextInput")),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, Some("LongTextInput")),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, Some("LongTextInput")),
        KeyBinding::new("ctrl-backspace", DeleteWordBack, Some("LongTextInput")),
        KeyBinding::new("ctrl-home", LogicalHome, Some("LongTextInput")),
        KeyBinding::new("ctrl-end", LogicalEnd, Some("LongTextInput")),
        KeyBinding::new("ctrl-shift-home", SelectLogicalHome, Some("LongTextInput")),
        KeyBinding::new("ctrl-shift-end", SelectLogicalEnd, Some("LongTextInput")),
        KeyBinding::new("ctrl-up", TextHome, Some("LongTextInput")),
        KeyBinding::new("ctrl-down", TextEnd, Some("LongTextInput")),
        KeyBinding::new("ctrl-shift-up", SelectTextHome, Some("LongTextInput")),
        KeyBinding::new("ctrl-shift-down", SelectTextEnd, Some("LongTextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("LongTextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("LongTextInput")),
        KeyBinding::new("up", Up, Some("LongTextInput")),
        KeyBinding::new("down", Down, Some("LongTextInput")),
        KeyBinding::new("shift-up", SelectUp, Some("LongTextInput")),
        KeyBinding::new("shift-down", SelectDown, Some("LongTextInput")),
        KeyBinding::new("pageup", PageUp, Some("LongTextInput")),
        KeyBinding::new("pagedown", PageDown, Some("LongTextInput")),
        KeyBinding::new("home", Home, Some("LongTextInput")),
        KeyBinding::new("end", End, Some("LongTextInput")),
        KeyBinding::new("shift-home", SelectHome, Some("LongTextInput")),
        KeyBinding::new("shift-end", SelectEnd, Some("LongTextInput")),
        KeyBinding::new("enter", Enter, Some("LongTextInput")),
        KeyBinding::new("shift-enter", Enter, Some("LongTextInput")),
        KeyBinding::new("ctrl-enter", Submit, Some("LongTextInput")),
        KeyBinding::new("escape", Escape, Some("LongTextInput")),
        KeyBinding::new("ctrl-a", SelectAll, Some("LongTextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("LongTextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("LongTextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("LongTextInput")),
    ]);
}
