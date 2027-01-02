use std::{borrow::Cow, ops::Range, time::Duration};

use blank_theme::ActiveTheme;
use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla,
    KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    Pixels, Point, ShapedLine, SharedString, Style, Subscription, Task, TextRun, UTF16Selection,
    UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::TextStyles;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Enter,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
    ]
);

/// Events emitted by a [`TextInput`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextInputEvent {
    /// The text changed.
    Changed,
    /// Enter was pressed. Carries the text. The field does not clear itself.
    Submitted(String),
}

/// How long the caret stays on, and then off, while a field has the keyboard.
const CARET_BLINK: Duration = Duration::from_millis(500);

/// A single-line text field. A GPUI entity: create it with
/// `cx.new(|cx| TextInput::new(window, cx))`.
pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    /// Whether what is typed is drawn as dots, as for a password.
    hidden: bool,
    /// The color of the text and the caret, where it isn't Blank's own.
    ink: Option<Hsla>,
    /// The most UTF-16 units that can be typed.
    max_length: Option<usize>,
    /// What each typed letter becomes.
    letters: Option<fn(char) -> char>,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    scroll_offset: Pixels,
    /// Whether the caret is drawn right now. It goes on and off while the field has the
    /// keyboard.
    caret_on: bool,
    /// The blinking. There is none while the keyboard is somewhere else.
    blink: Option<Task<()>>,
    _focus: [Subscription; 2],
}

impl TextInput {
    /// Creates an empty field.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let focus = [
            cx.on_focus(&focus_handle, window, |this, _window, cx| {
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
            hidden: false,
            ink: None,
            max_length: None,
            letters: None,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            scroll_offset: px(0.0),
            caret_on: true,
            blink: None,
            _focus: focus,
        }
    }

    /// Builder: the quiet text shown while the field is empty.
    pub fn with_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Builder: draws what is typed as dots, so a password stays hidden on screen.
    pub fn with_hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    /// Builder: takes no more than this many characters, counted as the web counts them: an
    /// emoji is two. Text that is set is never cut.
    pub fn with_max_length(mut self, max_length: usize) -> Self {
        self.max_length = Some(max_length);
        self
    }

    /// Builder: changes each letter as it is typed, such as a space to an underscore in a
    /// name that can't have spaces.
    pub fn with_letters(mut self, letters: fn(char) -> char) -> Self {
        self.letters = Some(letters);
        self
    }

    /// Builder: lets Tab move on to it from the field before.
    pub fn with_tab_stop(mut self) -> Self {
        self.focus_handle = self.focus_handle.clone().tab_stop(true);
        self
    }

    /// Lets Tab move on to it from the field before, once it is made.
    pub fn set_tab_stop(&mut self) {
        self.focus_handle = self.focus_handle.clone().tab_stop(true);
    }

    /// Builder: another color for the text and the caret, on a ground that isn't Blank's.
    pub fn with_ink(mut self, ink: Hsla) -> Self {
        self.ink = Some(ink);
        self
    }

    /// Changes the quiet text shown while the field is empty.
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

    /// Exactly what was typed or pasted, line breaks included.
    pub fn text(&self) -> &str {
        self.content.as_str()
    }

    /// Replaces the text and puts the caret at the end.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.keep_caret_on(cx);
        let text = text.into();
        let changed = self.content.as_str() != text;
        self.content = text.into();
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        if changed {
            cx.emit(TextInputEvent::Changed);
        }
        cx.notify();
    }

    /// Removes all text.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_text("", cx);
    }

    /// Returns true when the field has no text.
    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    /// Selects all the text.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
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

    /// Types text where the caret is, in place of what is selected.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn on_select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
        window.notify_text_selection_changed(&self.focus_handle);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.is_empty() {
            // Nowhere to move to: whoever holds this field may want the key.
            cx.propagate();
            return;
        }
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.is_empty() {
            // Nowhere to move to: whoever holds this field may want the key.
            cx.propagate();
            return;
        }
        self.move_to(self.content.len(), window, cx);
    }

    fn enter(&mut self, _: &Enter, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.content.as_str();
        if text.trim().is_empty() {
            // Nothing to send: whoever holds this field may want the key.
            cx.propagate();
            return;
        }
        cx.emit(TextInputEvent::Submitted(text.to_string()));
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        window.request_virtual_keyboard();

        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx)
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
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    /// Types what the clipboard holds where the caret is.
    pub fn paste_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = text.replace("\r\n", "\n");
            self.replace_text_in_range(None, &text, window, cx);
        }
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

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.keep_caret_on(cx);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }

        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        let display_index =
            line.closest_index_for_x(position.x - bounds.left() + self.scroll_offset);
        self.content_offset(display_index)
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.keep_caret_on(cx);
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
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

    /// The byte offset in what is drawn for a byte offset in what is typed.
    fn display_offset(&self, offset: usize) -> usize {
        if !self.hidden {
            return offset;
        }
        const DOT_BYTES: usize = '•'.len_utf8();
        let end = offset.min(self.content.len());
        self.content[..end].graphemes(true).count() * DOT_BYTES
    }

    /// The byte offset in what is typed for a byte offset in what is drawn.
    fn content_offset(&self, display_offset: usize) -> usize {
        if !self.hidden {
            return display_offset;
        }
        const DOT_BYTES: usize = '•'.len_utf8();
        let dots = display_offset / DOT_BYTES;
        self.content
            .grapheme_indices(true)
            .nth(dots)
            .map(|(offset, _)| offset)
            .unwrap_or(self.content.len())
    }

    /// Returns the text to shape on screen: line breaks and tabs become spaces, and a
    /// hidden field shows one dot for each letter.
    ///
    /// Each replaced character is a single byte, so byte offsets match the stored text.
    fn display_text(&self) -> SharedString {
        if self.hidden && !self.content.is_empty() {
            return self
                .content
                .graphemes(true)
                .map(|_| '•')
                .collect::<String>()
                .into();
        }
        if self
            .content
            .bytes()
            .any(|byte| matches!(byte, b'\n' | b'\r' | b'\t'))
        {
            self.content
                .chars()
                .map(|ch| match ch {
                    '\n' | '\r' | '\t' => ' ',
                    _ => ch,
                })
                .collect::<String>()
                .into()
        } else {
            self.content.clone()
        }
    }
}

impl EntityInputHandler for TextInput {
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
        self.keep_caret_on(cx);
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = match self.max_length {
            Some(max) => fitting(&self.content, &range, new_text, max),
            None => new_text,
        };
        let new_text: &str = &match self.letters {
            Some(letters) => new_text.chars().map(letters).collect::<String>().into(),
            None => Cow::Borrowed(new_text),
        };

        let new_content =
            self.content[0..range.start].to_owned() + new_text + &self.content[range.end..];
        let changed = new_content != self.content.as_str();
        self.content = new_content.into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        if changed {
            cx.emit(TextInputEvent::Changed);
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
        self.keep_caret_on(cx);
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let new_content =
            self.content[0..range.start].to_owned() + new_text + &self.content[range.end..];
        let changed = new_content != self.content.as_str();
        self.content = new_content.into();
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

        if changed {
            cx.emit(TextInputEvent::Changed);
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
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.display_text() {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        Some(Bounds::from_corners(
            point(
                bounds.left() + last_layout.x_for_index(self.display_offset(range.start))
                    - self.scroll_offset,
                bounds.top(),
            ),
            point(
                bounds.left() + last_layout.x_for_index(self.display_offset(range.end))
                    - self.scroll_offset,
                bounds.bottom(),
            ),
        ))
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
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;

        if last_layout.text != self.display_text() {
            return None;
        }
        let utf8_index = last_layout.closest_index_for_x(line_point.x + self.scroll_offset);
        Some(self.offset_to_utf16(self.content_offset(utf8_index)))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    line: Option<ShapedLine>,
    line_origin: Point<Pixels>,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    /// The height of the line as it was laid out. A field in a floating part is painted
    /// without the text style around it, so painting cannot ask for it again.
    line_height: Pixels,
}

impl Element for TextElement {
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
        style.size.height = window.line_height().into();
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
        let (content, selected_range, cursor, marked_range, display_text, placeholder, ink) = {
            let input = self.input.read(cx);
            let selected = input.selected_range.clone();
            let cursor = input.cursor_offset();
            let marked = input.marked_range.clone();
            (
                input.content.clone(),
                input.display_offset(selected.start)..input.display_offset(selected.end),
                input.display_offset(cursor),
                marked.map(|range| {
                    input.display_offset(range.start)..input.display_offset(range.end)
                }),
                input.display_text(),
                input.placeholder.clone(),
                input.ink,
            )
        };
        let style = window.text_style();
        let colors = cx.theme().colors;
        let ink = ink.unwrap_or(colors.ink);

        let (display_text, text_color) = if content.is_empty() {
            (placeholder, colors.hint)
        } else {
            (display_text, ink)
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked_range) = marked_range {
            vec![
                TextRun {
                    len: marked_range.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked_range.end - marked_range.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: display_text.len() - marked_range.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let cursor_pos = line.x_for_index(cursor);
        let max_cursor_x = (bounds.size.width - px(1.0)).max(px(0.0));
        let max_offset = (line.width() + px(1.0) - bounds.size.width).max(px(0.0));
        let scroll_offset = self.input.update(cx, |input, _cx| {
            if !input.focus_handle.is_focused(window) {
                // Nobody writes here: the text shows from its start.
                input.scroll_offset = px(0.0);
            } else if cursor_pos < input.scroll_offset {
                input.scroll_offset = cursor_pos;
            } else if cursor_pos > input.scroll_offset + max_cursor_x {
                input.scroll_offset = cursor_pos - max_cursor_x;
            }
            input.scroll_offset = input.scroll_offset.max(px(0.0)).min(max_offset);
            input.scroll_offset
        });
        let line_origin = point(bounds.left() - scroll_offset, bounds.top());
        let (selection, cursor) = if selected_range.is_empty() {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(
                            bounds.left() + cursor_pos - scroll_offset,
                            bounds.center().y - (window.line_height() - px(2.0)) / 2.0,
                        ),
                        size(px(1.), window.line_height() - px(2.0)),
                    ),
                    ink,
                )),
            )
        } else {
            (
                Some(fill(
                    Bounds::from_corners(
                        point(
                            bounds.left() + line.x_for_index(selected_range.start) - scroll_offset,
                            bounds.top(),
                        ),
                        point(
                            bounds.left() + line.x_for_index(selected_range.end) - scroll_offset,
                            bounds.bottom(),
                        ),
                    ),
                    colors.pick,
                )),
                None,
            )
        };
        PrepaintState {
            line: Some(line),
            line_origin,
            cursor,
            selection,
            line_height: window.line_height(),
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
        let (focus_handle, caret_on) = {
            let input = self.input.read(cx);
            (input.focus_handle.clone(), input.caret_on)
        };
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let selection = prepaint.selection.take();
        let cursor = if caret_on && focus_handle.is_focused(window) {
            prepaint.cursor.take()
        } else {
            None
        };
        let line = prepaint.line.take().unwrap();
        let line_origin = prepaint.line_origin;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = selection {
                window.paint_quad(selection);
            }
            line.paint(
                line_origin,
                prepaint.line_height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .unwrap();
            if let Some(cursor) = cursor {
                window.paint_quad(cursor);
            }
        });

        self.input.update(cx, |input, _cx| {
            input.last_layout = Some(line);
            input.last_bounds = Some(bounds);
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .key_context("TextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { input: cx.entity() })
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<TextInputEvent> for TextInput {}

/// The standard box a text field sits in: 28 px high, radius 6 px, a 1 px edge line,
/// the field background, 9 px left and right, body text in ink. The holder adds the
/// field and anything that belongs beside it, and may change the border colour.
pub fn field_box(cx: &App) -> gpui::Div {
    let colors = cx.theme().colors;
    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .h(px(28.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(colors.edge)
        .bg(colors.field)
        .overflow_hidden()
        .text_body()
        .text_color(colors.ink)
}

/// As much of `new_text` as still fits when it replaces `range` of `content`, which may hold
/// `max` UTF-16 units.
pub(crate) fn fitting<'a>(
    content: &str,
    range: &Range<usize>,
    new_text: &'a str,
    max: usize,
) -> &'a str {
    let units = |text: &str| text.encode_utf16().count();
    let stays = units(&content[..range.start]) + units(&content[range.end..]);
    let mut room = max.saturating_sub(stays);
    for (at, letter) in new_text.grapheme_indices(true) {
        let Some(left) = room.checked_sub(units(letter)) else {
            return &new_text[..at];
        };
        room = left;
    }
    new_text
}

/// Registers the field's key bindings (key context "TextInput"). Call once at start-up.
pub fn bind_text_input_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("cmd-a", SelectAll, Some("TextInput")),
        KeyBinding::new("cmd-v", Paste, Some("TextInput")),
        KeyBinding::new("cmd-c", Copy, Some("TextInput")),
        KeyBinding::new("cmd-x", Cut, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        KeyBinding::new("enter", Enter, Some("TextInput")),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some("TextInput")),
    ]);

    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        KeyBinding::new("enter", Enter, Some("TextInput")),
    ]);
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn typed_text_is_cut_where_the_field_is_full() {
        assert_eq!(fitting("kitchen", &(7..7), " offer", 10), " of");
        assert_eq!(
            fitting("kitchen", &(0..7), "a new kitchen", 10),
            "a new kitc"
        );
        assert_eq!(fitting("offer ", &(6..6), "🎉", 7), "");
        assert_eq!(fitting("too long", &(0..3), "", 4), "");
    }
}
