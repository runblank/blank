//! Application shell and entrypoint for the `blank` desktop app.

pub mod action_time;
pub mod actions;
pub mod ai_logo;
pub mod app;
pub mod attention;
pub mod bar;
pub mod board_view;
pub mod calendar_view;
mod days;
#[cfg(target_os = "linux")]
mod desktop_entry;
#[cfg(target_os = "macos")]
mod dock_icon;
pub mod file_field;
pub mod file_view;
pub mod first_run;
pub mod hand_over;
mod history;
pub mod list;
pub mod list_choices;
pub mod list_filters;
pub mod list_form;
pub mod list_select;
pub mod list_tiles;
pub mod look;
pub mod mail_beside;
pub mod mail_connect;
pub mod mail_list_text;
pub mod mail_logo;
pub mod mail_thread;
pub mod mail_thread_format;
pub mod mail_thread_text;
pub mod mail_view;
pub mod mail_write;
pub mod moving;
pub mod new_file;
pub mod page;
pub mod page_chart;
pub mod page_timeline;
pub mod picture;
pub mod plan;
pub mod proof_view;
pub mod quote;
pub mod reduce_motion;
pub mod restore;
mod room;
pub mod scheduled;
pub mod settings;
pub mod settings_cloud;
pub mod setup_preview;
pub mod sheet;
pub mod sheet_actions;
pub mod sheet_edit;
pub mod sheet_emails;
pub mod sheet_group_add;
pub mod sheet_whatsapp;
pub mod side_list;
pub mod sign_in;
pub mod store;
pub mod store_mail;
pub mod store_scheduled;
pub mod store_sidebar;
pub mod store_whatsapp;
pub mod timeline_view;
pub mod today;
pub mod tour;
pub mod update;
pub mod upgrade;
pub mod voice;
pub mod voice_language;
pub mod voice_pill;
pub mod week_view;
pub mod whatsapp;

use std::path::PathBuf;

use blank_theme::{Theme, ThemeMode};
use gpui::App;

use crate::{
    actions::{NewWindow, Quit, bind_default_keys},
    app::{install_menus, open_blank_window, open_blank_window_with, watch_inbox},
};

/// Launches the `blank` GPUI desktop application, showing the file at `opening` when given.
pub fn run(opening: Option<PathBuf>) {
    #[cfg(target_os = "linux")]
    desktop_entry::install();
    let inbox = hand_over::Inbox::default();
    let _listening =
        store::state_folder().and_then(|folder| hand_over::listen(&folder, inbox.clone()));
    let application = gpui_platform::application();
    #[cfg(target_os = "macos")]
    {
        let opened = inbox.clone();
        application.on_open_urls(move |addresses| {
            for address in addresses {
                match hand_over::path_from_url(&address) {
                    Some(path) => opened.push(path),
                    None => tracing::warn!("ignoring an address that is not a file"),
                }
            }
        });
    }
    application.run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        dock_icon::show();
        cx.set_app_identity("dev.blank.app", "Blank");
        if let Err(error) = blank_ui::load_fonts(cx) {
            tracing::error!(%error, "failed to load fonts");
        }
        let look = store::state_folder()
            .map(|folder| blank_theme::read_look(&folder))
            .unwrap_or(ThemeMode::Light);
        Theme::init(cx, look);
        bind_default_keys(cx);
        blank_ui::bind_text_input_keys(cx);
        blank_ui::bind_control_keys(cx);
        blank_ui::bind_field_keys(cx);
        mail_thread_text::bind_mail_text_keys(cx);
        board_view::bind_board_keys(cx);
        sheet_emails::bind_sheet_email_keys(cx);
        blank_ui::bind_row_menu_keys(cx);
        blank_ui::bind_sidebar_keys(cx);
        calendar_view::bind_calendar_keys(cx);
        timeline_view::bind_timeline_keys(cx);
        week_view::bind_week_keys(cx);

        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_action(|_: &NewWindow, cx| {
            open_blank_window(cx);
            reduce_motion::watch(cx);
        });

        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        store::open_shared(cx, Some(blank_client::blank_sign_in()));
        update::open_shared(cx, update::UpdateSteps::real());
        whatsapp::call_sound::open_shared(cx);
        install_menus(cx);
        open_blank_window_with(cx, opening);
        reduce_motion::start(cx);
        watch_inbox(cx, inbox);
        cx.activate(true);
    });
}

pub mod cloud;
pub mod cloud_file;
pub mod cloud_time;
pub mod ended;
pub mod moving_up;
