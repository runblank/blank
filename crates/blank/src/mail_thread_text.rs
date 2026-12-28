//! Selectable text inside a thread's emails.

use std::ops::Range;

use blank_theme::{ActiveTheme, ThemeMode};
use blank_ui::TextStyles;
use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId, FocusHandle,
    GlobalElementId, InspectorElementId, IntoElement, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, SharedString, Style,
    TextAlign, TextRun, UnderlineStyle, Window, WrappedLine, actions, div, point, prelude::*, px,
    relative,
};

actions!(mail_thread_text, [CopySelection, SelectAllText]);

/// Registers the key bindings that copy or select all in a thread's email text.
pub fn bind_mail_text_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-c", CopySelection, Some("MailText")),
        KeyBinding::new("cmd-a", SelectAllText, Some("MailText")),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-c", CopySelection, Some("MailText")),
        KeyBinding::new("ctrl-a", SelectAllText, Some("MailText")),
    ]);
}

/// Text a person can select and copy, keeping its line breaks and wrapping.
pub struct MailText {
    content: SharedString,
    links: Vec<Link>,
    focus: FocusHandle,
    anchor: usize,
    head: usize,
    selecting: bool,
    hovered_link: Option<usize>,
    last_lines: Option<Vec<WrappedLine>>,
    last_text: SharedString,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
    last_selection: Range<usize>,
    last_width: Option<Pixels>,
    last_font_size: Option<Pixels>,
    last_mode: Option<ThemeMode>,
}

#[derive(Clone)]
struct Link {
    range: Range<usize>,
    target: String,
}

impl MailText {
    /// Selectable text showing `text`.
    pub fn new(text: impl Into<String>, cx: &mut Context<Self>) -> Self {
        let content: SharedString = text.into().into();
        let links = find_links(content.as_ref());
        Self {
            content,
            links,
            focus: cx.focus_handle(),
            anchor: 0,
            head: 0,
            selecting: false,
            hovered_link: None,
            last_lines: None,
            last_text: SharedString::default(),
            last_bounds: None,
            last_line_height: px(18.0),
            last_selection: 0..0,
            last_width: None,
            last_font_size: None,
            last_mode: None,
        }
    }

    /// Changes the text shown, clearing any selection.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let text: SharedString = text.into().into();
        if self.content != text {
            self.content = text;
            self.links = find_links(self.content.as_ref());
            self.anchor = 0;
            self.head = 0;
            self.selecting = false;
            self.hovered_link = None;
            self.last_lines = None;
            cx.notify();
        }
    }

    fn selection(&self) -> Range<usize> {
        let (start, end) = if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        };
        start.min(self.content.len())..end.min(self.content.len())
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        let (Some(lines), Some(bounds)) = (self.last_lines.as_ref(), self.last_bounds.as_ref())
        else {
            return 0;
        };
        if self.last_text != self.content {
            return 0;
        }
        offset_for_point(
            lines,
            self.content.as_ref(),
            position.x - bounds.left(),
            position.y - bounds.top(),
            self.last_line_height,
        )
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let index = self.index_at(event.position);
        if event.click_count >= 2 {
            let range = word_range_at(self.content.as_ref(), index);
            self.anchor = range.start;
            self.head = range.end;
            self.selecting = false;
        } else if event.modifiers.shift {
            self.head = index;
            self.selecting = true;
        } else {
            self.anchor = index;
            self.head = index;
            self.selecting = true;
        }
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selecting && event.dragging() {
            let index = self.index_at(event.position);
            if self.head != index {
                self.head = index;
                cx.notify();
            }
            return;
        }
        let hovered = self.link_at(self.index_at(event.position));
        if hovered != self.hovered_link {
            self.hovered_link = hovered;
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let was_selecting = self.selecting;
        self.selecting = false;
        let clicked = self.anchor == self.head;
        if was_selecting && clicked {
            let index = self.index_at(event.position);
            if let Some(link) = self.link_at(index) {
                let target = self.links[link].target.clone();
                cx.open_url(&target);
            }
        }
        cx.notify();
    }

    fn link_at(&self, index: usize) -> Option<usize> {
        let index = if index == self.content.len() && index > 0 {
            index - 1
        } else {
            index
        };
        self.links
            .iter()
            .position(|link| link.range.contains(&index))
    }

    fn on_mouse_up_out(&mut self, _: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.selecting = false;
            cx.notify();
        }
    }

    fn copy(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<Self>) {
        let selection = self.selection();
        if !selection.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[selection].to_string(),
            ));
        }
    }

    fn select_all(&mut self, _: &SelectAllText, _: &mut Window, cx: &mut Context<Self>) {
        self.anchor = 0;
        self.head = self.content.len();
        self.selecting = false;
        cx.notify();
    }
}

impl Render for MailText {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        div()
            .id(("mail-text", cx.entity_id()))
            .relative()
            .w_full()
            .min_w_0()
            .text_body()
            .text_color(colors.ink)
            .track_focus(&self.focus)
            .key_context("MailText")
            .cursor(if self.hovered_link.is_some() {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            })
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::select_all))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up_out))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .opacity(0.0)
                    .child(self.content.clone()),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .child(MailTextElement { text: cx.entity() }),
            )
    }
}

struct MailTextElement {
    text: gpui::Entity<MailText>,
}

struct Prepaint {
    lines: Vec<WrappedLine>,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    text: SharedString,
    selection: Range<usize>,
    font_size: Pixels,
    mode: ThemeMode,
}

impl Element for MailTextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.pixel_snap(
            style
                .line_height
                .to_pixels(font_size.into(), window.rem_size()),
        );
        let mode = cx.theme().mode;
        let colors = cx.theme().colors;
        let (text, selection, cached) = self.text.update(cx, |state, _| {
            let selection = state.selection();
            let reusable = state.last_text == state.content
                && state.last_selection == selection
                && state.last_width == Some(bounds.size.width)
                && state.last_font_size == Some(font_size)
                && state.last_line_height == line_height
                && state.last_mode == Some(mode);
            let cached = if reusable {
                state.last_lines.take()
            } else {
                state.last_lines = None;
                None
            };
            (state.content.clone(), selection, cached)
        });
        let lines = if let Some(lines) = cached {
            lines
        } else {
            let links = {
                let state = self.text.read(cx);
                state.links.clone()
            };
            let mut breaks = vec![0, text.len()];
            if !selection.is_empty() {
                breaks.push(selection.start);
                breaks.push(selection.end);
            }
            for link in &links {
                breaks.push(link.range.start);
                breaks.push(link.range.end);
            }
            breaks.sort_unstable();
            breaks.dedup();
            let mut runs = Vec::new();
            for pair in breaks.windows(2) {
                let len = pair[1] - pair[0];
                if len == 0 {
                    continue;
                }
                let selected = selection.start <= pair[0] && pair[0] < selection.end;
                let link = links
                    .iter()
                    .any(|link| link.range.start <= pair[0] && pair[1] <= link.range.end);
                runs.push(TextRun {
                    len,
                    font: style.font(),
                    color: if link { colors.main } else { colors.ink },
                    background_color: selected.then_some(colors.pick),
                    underline: link.then_some(UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(colors.main),
                        wavy: false,
                    }),
                    strikethrough: None,
                });
            }
            window
                .text_system()
                .shape_text(
                    text.clone(),
                    font_size,
                    &runs,
                    Some(bounds.size.width),
                    None,
                )
                .map(|lines| lines.into_iter().collect())
                .unwrap_or_default()
        };
        Prepaint {
            lines,
            bounds,
            line_height,
            text,
            selection,
            font_size,
            mode,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lines = std::mem::take(&mut prepaint.lines);
        let bounds = prepaint.bounds;
        let line_height = prepaint.line_height;
        let text = prepaint.text.clone();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let mut y = bounds.top();
            for line in &lines {
                line.paint(
                    point(bounds.left(), y),
                    line_height,
                    TextAlign::Left,
                    Some(bounds),
                    window,
                    cx,
                )
                .ok();
                y += line_height * ((line.wrap_boundaries().len() + 1) as f32);
            }
        });
        let selection = prepaint.selection.clone();
        let font_size = prepaint.font_size;
        let mode = prepaint.mode;
        self.text.update(cx, |state, _| {
            state.last_lines = Some(lines);
            state.last_bounds = Some(bounds);
            state.last_line_height = line_height;
            state.last_text = text;
            state.last_selection = selection;
            state.last_width = Some(bounds.size.width);
            state.last_font_size = Some(font_size);
            state.last_mode = Some(mode);
        });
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

/// The byte offsets within one paragraph at which its wrapped rows start.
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

fn offset_for_point(
    lines: &[WrappedLine],
    text: &str,
    x: Pixels,
    y: Pixels,
    line_height: Pixels,
) -> usize {
    let paras = paragraph_ranges(text);
    if paras.len() != lines.len() || line_height <= px(0.0) {
        return 0;
    }
    let rows: usize = lines.iter().map(|line| row_starts(line).len()).sum();
    if rows == 0 {
        return 0;
    }
    let row = ((y / line_height) as isize).clamp(0, rows as isize - 1) as usize;
    let mut base = 0usize;
    for (p, (para_start, para_len)) in paras.iter().enumerate() {
        let starts = row_starts(&lines[p]);
        if row < base + starts.len() {
            let local_row = row - base;
            let row_start = starts[local_row];
            let row_end = starts.get(local_row + 1).copied().unwrap_or(*para_len);
            let local_pos = point(x.max(px(0.0)), line_height * local_row as f32);
            let local = match lines[p].index_for_position(local_pos, line_height) {
                Ok(index) | Err(index) => index,
            };
            let local = local.clamp(row_start, row_end);
            let offset = (*para_start + local).min(text.len());
            return clamp_to_boundary(text, offset);
        }
        base += starts.len();
    }
    0
}

fn clamp_to_boundary(text: &str, mut offset: usize) -> usize {
    offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

fn char_class(ch: char) -> u8 {
    if ch.is_alphanumeric() || ch == '_' {
        1
    } else if ch.is_whitespace() {
        0
    } else {
        2
    }
}

/// The web and mail addresses in `text` that a click may open.
fn find_links(text: &str) -> Vec<Link> {
    const SCHEMES: [&str; 3] = ["https://", "http://", "mailto:"];
    let mut links = Vec::new();
    let mut index = 0usize;
    while index < text.len() {
        let rest = &text[index..];
        let scheme = SCHEMES.iter().find_map(|scheme| {
            rest.get(..scheme.len())
                .filter(|head| head.eq_ignore_ascii_case(scheme))
                .map(|_| scheme.len())
        });
        if let Some(scheme_len) = scheme {
            let boundary = text[..index]
                .chars()
                .next_back()
                .is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '.'));
            if boundary {
                let mut end = index + scheme_len;
                while end < text.len() {
                    let Some(ch) = text[end..].chars().next() else {
                        break;
                    };
                    if ch.is_whitespace() || matches!(ch, '<' | '>' | '"') {
                        break;
                    }
                    end += ch.len_utf8();
                }
                while end > index + scheme_len {
                    let Some(last) = text[..end].chars().next_back() else {
                        break;
                    };
                    if ".,;:!?)]}'".contains(last) {
                        end -= last.len_utf8();
                    } else {
                        break;
                    }
                }
                if end > index + scheme_len {
                    links.push(Link {
                        range: index..end,
                        target: text[index..end].to_string(),
                    });
                    index = end;
                    continue;
                }
            }
        }
        let Some(ch) = text[index..].chars().next() else {
            break;
        };
        index += ch.len_utf8();
    }
    links
}

fn word_range_at(text: &str, offset: usize) -> Range<usize> {
    let offset = clamp_to_boundary(text, offset);
    let mut start = offset;
    let mut end = offset;
    let Some(ch) = text[offset..].chars().next() else {
        return start..end;
    };
    if ch.is_whitespace() {
        return start..end;
    }
    let class = char_class(ch);
    while start > 0 {
        let Some(previous) = text[..start].chars().next_back() else {
            break;
        };
        if char_class(previous) != class {
            break;
        }
        start -= previous.len_utf8();
    }
    while end < text.len() {
        let Some(next) = text[end..].chars().next() else {
            break;
        };
        if char_class(next) != class {
            break;
        }
        end += next.len_utf8();
    }
    start..end
}
