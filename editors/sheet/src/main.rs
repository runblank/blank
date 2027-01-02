//! The Excel editor program.

use blank_editor_host::{Editor, HostSink};
use blank_editor_wire::{FileKind, MCP_MODE, ToBlank};
use egui::{Event, Key};
use gridcraft_engine::Session;
use gridcraft_ui_egui::{Chrome, Services, SheetApp, clean_error, fonts, framework};
use serde_json::json;
use std::ffi::OsStr;

mod mcp;
struct Sheet {
    app: SheetApp,
    /// What GridCraft would drop in this pass, for the next one.
    waiting: Vec<Event>,
    /// How many passes still go by without the mouse and the keyboard, once the computer's fonts
    /// are found.
    deaf: Option<u8>,
}

/// How many of `events` one pass may take. GridCraft drops whatever follows the key that opens
/// or closes a cell in the same pass, so the rest has to wait for the next one.
fn one_pass(events: &[Event], cell_open: bool) -> usize {
    let arrow = |key: &Key| {
        matches!(
            key,
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
        )
    };
    let turns = |event: &Event| match event {
        Event::Text(_) => !cell_open,
        Event::Key {
            key, pressed: true, ..
        } if cell_open => matches!(key, Key::Enter | Key::Tab | Key::Escape) || arrow(key),
        Event::Key {
            key, pressed: true, ..
        } => matches!(key, Key::F2 | Key::Backspace),
        _ => false,
    };
    let dropped = |event: &Event| match event {
        Event::Text(_) | Event::Paste(_) => true,
        Event::Key {
            key, pressed: true, ..
        } => !arrow(key),
        _ => false,
    };
    match events.iter().position(turns) {
        Some(at) if events[at + 1..].iter().any(dropped) => at + 1,
        _ => events.len(),
    }
}

impl Editor for Sheet {
    fn setup(ctx: &egui::Context, dark: bool) {
        framework::install_headless(ctx);
        SheetApp::setup_context(ctx, dark);
    }

    fn open(_ctx: &egui::Context, path: &str, host: &HostSink) -> Result<Self, String> {
        let sink = host.clone();
        let services = Services {
            open_url: Some(Box::new(move |url| {
                sink.send(ToBlank::OpenUrl {
                    url: url.to_string(),
                })
            })),
            ..Default::default()
        };
        let mut app = SheetApp::new(Session::new(), services);
        app.chrome = Chrome {
            title_bar: false,
            file_tab: false,
        };
        // Open straight through the engine and drop its message-box requests: the open
        // warnings belong in GridCraft's notice bar, not in a modal dialog over the sheet.
        let result = app
            .session
            .run("file.open", json!({"path": path}))
            .map_err(|error| clean_error(&error))?;
        let _ = app.session.take_ui_requests();
        app.after_open(Some(path), &result);
        app.after_engine();
        Ok(Self {
            app,
            waiting: Vec::new(),
            deaf: None,
        })
    }

    fn before(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let mut events = std::mem::take(&mut self.waiting);
        events.append(&mut raw.events);
        let cell_open = self.app.editor.is_some();
        // GridCraft draws nothing in the pass that puts the computer's fonts in place, and the
        // pass after it can't tell what lies under the mouse.
        if self.deaf.is_none() && self.app.fonts_ready && fonts::scan_done() {
            self.deaf = Some(2);
        }
        let taken = if let Some(left @ 1..) = &mut self.deaf {
            *left -= 1;
            0
        } else if cell_open || !ctx.text_edit_focused() {
            one_pass(&events, cell_open)
        } else {
            // A text field of a dialog takes everything in one pass.
            events.len()
        };
        self.waiting = events.split_off(taken);
        raw.events = events;
        self.app.raw_input_hook(ctx, raw);
        self.app.before_input(ctx);
    }

    fn logic(&mut self, ctx: &egui::Context) {
        if !self.waiting.is_empty() {
            ctx.request_repaint();
        }
        self.app.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        self.app.ui(ui);
    }

    fn dirty(&self) -> bool {
        self.app
            .session
            .active()
            .is_some_and(|document| document.is_dirty())
    }

    fn save(&mut self, commit_drafts: bool) -> Result<bool, String> {
        if commit_drafts {
            if !self.app.commit_edit(0, 0, false, false) {
                return Err(self
                    .app
                    .message
                    .take()
                    .map(|(_, message)| message)
                    .unwrap_or_else(|| "The cell being edited can't be entered.".into()));
            }
            self.app
                .commit_text_box_edit()
                .map_err(|error| clean_error(&error))?;
        }
        if !self
            .app
            .session
            .active()
            .is_some_and(|document| document.is_dirty())
        {
            return Ok(false);
        }
        self.app.store_view_state();
        let result = if commit_drafts {
            self.app.run("file.save", json!({}))
        } else {
            // What GridCraft's own AutoSave runs: save the workbook as it is, leaving a cell
            // or text box that is still being edited open.
            self.app.session.run("file.save", json!({}))
        };
        if commit_drafts {
            self.app.after_engine();
        }
        result.map(|_| true).map_err(|error| clean_error(&error))
    }

    fn reload(&mut self, _ctx: &egui::Context, path: &str) -> Result<(), String> {
        self.app.cancel_edit();
        self.app.cancel_text_box_edit();
        self.app
            .run("file.close", json!({"force": true, "document": true}))
            .map_err(|error| clean_error(&error))?;
        self.app.after_engine();
        let result = self
            .app
            .session
            .run("file.open", json!({"path": path}))
            .map_err(|error| clean_error(&error))?;
        let _ = self.app.session.take_ui_requests();
        self.app.after_open(Some(path), &result);
        self.app.after_engine();
        Ok(())
    }

    fn set_dark(&mut self, dark: bool) {
        self.app.ui.system_theme = false;
        self.app.ui.dark = dark;
    }
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(OsStr::new(MCP_MODE)) {
        std::process::exit(mcp::run(args));
    }
    blank_editor_host::run::<Sheet>(FileKind::Sheet, env!("CARGO_PKG_VERSION"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_follows_the_key_that_opens_or_closes_a_cell_waits() {
        let key = |key, pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let letter = |typed: Key, text: &str| {
            vec![
                key(typed, true),
                Event::Text(text.into()),
                key(typed, false),
            ]
        };
        let word = [letter(Key::A, "a"), letter(Key::B, "b")].concat();
        let entered = [
            letter(Key::B, "b"),
            vec![key(Key::Enter, true), key(Key::Enter, false)],
            letter(Key::C, "c"),
        ]
        .concat();
        let held = vec![key(Key::ArrowDown, true); 4];

        assert_eq!(one_pass(&word, false), 2);
        assert_eq!(one_pass(&word, true), word.len());
        assert_eq!(one_pass(&letter(Key::A, "a"), false), 3);
        assert_eq!(one_pass(&entered, true), 4);
        assert_eq!(one_pass(&held, true), held.len());
        assert_eq!(one_pass(&held, false), held.len());
    }
}
