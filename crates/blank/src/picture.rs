//! Draws a screen of the app into a PNG picture without showing a window.

use blank_core::{
    BoardPage, CalendarPage, History, ListPage, ListViewKind, Page, Sheet, SheetRef, TimelinePage,
    TodayItem, Workspace,
};
use blank_theme::ThemeMode;

/// Which screen the picture shows, with the content the screen is given.
#[derive(Clone, Debug)]
pub enum Screen {
    /// Today's rows.
    Today,
    /// A list, with its new-row form open when asked.
    List {
        /// The id of the list in the workspace.
        list: String,
        /// The rows and columns the list shows.
        page: ListPage,
        /// Whether the new-row form is open under the rows.
        new_row_form_open: bool,
        /// The board or calendar a look chose, without saving it for the person.
        view: Option<ListViewKind>,
        /// The list's board rows, when the look asked for its board.
        board: Option<Box<BoardPage>>,
        /// The list's calendar rows, when the look asked for its calendar.
        calendar: Option<Box<CalendarPage>>,
        /// The list's timeline rows, when the look asked for its timeline.
        timeline: Option<Box<TimelinePage>>,
        /// The month the calendar shows, or the timeline opens on, as `YYYY-MM`.
        month: Option<String>,
        /// Any day of the week to show for a calendar, as `YYYY-MM-DD`.
        week: Option<String>,
        /// Today's date as `YYYY-MM-DD`, for the calendar's today mark.
        day: Option<String>,
    },
    /// One record's sheet.
    Record {
        /// Which record the sheet is for.
        at: SheetRef,
        /// The sheet the record shows.
        sheet: Sheet,
        /// The record's history when it has been read.
        history: Option<History>,
    },
    /// One of the workspace's pages.
    Page {
        /// The id of the page in the workspace.
        id: String,
        /// The blocks the page shows.
        page: Page,
        /// Today's date as `YYYY-MM-DD`, for calendars. `None` when it is not known.
        day: Option<String>,
    },
}

/// Everything one picture is made from.
pub struct PictureRequest {
    /// The workspace's pages, lists and day, as the sidebar and Today show them.
    pub workspace: Workspace,
    /// Today's rows.
    pub today: Vec<TodayItem>,
    /// Which screen to show.
    pub screen: Screen,
    /// The window's size in points. `None` is 1440 by 900.
    pub size: Option<(f32, f32)>,
    /// Light or dark.
    pub mode: ThemeMode,
}

/// Draws `request` into PNG bytes, or says in plain words why it could not.
pub fn draw(request: PictureRequest) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "macos")]
    {
        macos::draw(request)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = request;
        Err("Pictures are not available on this computer yet.".to_string())
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::{Arc, OnceLock};

    use blank_core::{ListViewKind, Place};
    use blank_theme::Theme;
    use gpui::{App, AppContext, Entity, HeadlessAppContext, PlatformTextSystem, Window, px, size};

    use super::{PictureRequest, Screen};
    use crate::app::BlankWindow;

    /// The longest side of a picture, in pixels.
    const LONGEST_SIDE: u32 = 1568;

    pub(super) fn draw(request: PictureRequest) -> Result<Vec<u8>, String> {
        let (width, height) = request.size.unwrap_or((1440.0, 900.0));
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err("The picture needs a positive width and height.".to_string());
        }
        if let Screen::List { list, .. } = &request.screen
            && !request
                .workspace
                .lists
                .iter()
                .any(|known| &known.id == list)
        {
            return Err(format!("The workspace has no list named {list}."));
        }
        if let Screen::Page { id, .. } = &request.screen
            && !request.workspace.pages.iter().any(|known| &known.id == id)
        {
            return Err(format!("The workspace has no page named {id}."));
        }

        let mut cx = HeadlessAppContext::with_platform(text_system(), Arc::new(()), || {
            gpui_platform::current_headless_renderer()
        });
        let mode = request.mode;
        cx.update(|cx| {
            cx.set_global(Theme::for_mode(mode));
            cx.set_reduce_motion(true);
            if let Err(error) = blank_ui::load_fonts(cx) {
                tracing::error!(%error, "failed to load fonts");
            }
        });

        let PictureRequest {
            workspace,
            today,
            screen,
            ..
        } = request;

        let window = cx
            .open_window(size(px(width), px(height)), move |window, cx| {
                let root = cx.new(|cx| BlankWindow::new(workspace, today, window, cx));
                show_screen(&root, window, cx, screen);
                root
            })
            .map_err(|error| format!("The picture could not be made: {error:#}"))?;

        // Draw at one pixel per point.
        cx.simulate_window_scale_factor_change(window.into(), 1.0);
        cx.run_until_parked();

        let image = cx
            .update_window(window.into(), |_, window, cx| {
                let clear = window.draw(cx);
                clear.clear(cx);
                window.render_to_image()
            })
            .map_err(|error| format!("The picture could not be drawn: {error:#}"))?
            .map_err(|error| format!("The picture could not be drawn: {error:#}"))?;

        let (width, height) = image.dimensions();
        let image = if width.max(height) > LONGEST_SIDE {
            let scale = LONGEST_SIDE as f32 / width.max(height) as f32;
            let width = ((width as f32 * scale).round() as u32).max(1);
            let height = ((height as f32 * scale).round() as u32).max(1);
            image::imageops::resize(&image, width, height, image::imageops::FilterType::Triangle)
        } else {
            image
        };

        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .map_err(|error| format!("The picture could not be written: {error}"))?;
        Ok(bytes)
    }

    /// The computer's text system, made once. Text is shaped the same way on every picture.
    fn text_system() -> Arc<dyn PlatformTextSystem> {
        static TEXT_SYSTEM: OnceLock<Arc<dyn PlatformTextSystem>> = OnceLock::new();
        TEXT_SYSTEM
            .get_or_init(|| gpui_platform::current_platform(false).text_system())
            .clone()
    }

    fn show_screen(root: &Entity<BlankWindow>, window: &mut Window, cx: &mut App, screen: Screen) {
        match screen {
            Screen::Today => {}
            Screen::List {
                list,
                page,
                new_row_form_open,
                view,
                board,
                calendar,
                timeline,
                month,
                week,
                day,
            } => {
                root.update(cx, |root, cx| {
                    root.go_to(Place::List(list.clone()), cx);
                    root.list().clone().update(cx, |list_view, cx| {
                        list_view.set_list(list, cx);
                        if let Some(day) = day {
                            list_view.set_today_for_scene(&day);
                        }
                        list_view.show(page, cx);
                        list_view.show_view_for_picture(view.unwrap_or(ListViewKind::List), cx);
                        if let Some(board) = board {
                            list_view.show_board(*board, cx);
                        }
                        if let Some(calendar) = calendar {
                            list_view.show_calendar(*calendar, cx);
                        }
                        if let Some(timeline) = timeline {
                            list_view.show_timeline(*timeline, cx);
                        }
                        if let Some(month) = month {
                            if view == Some(ListViewKind::Timeline) {
                                list_view.show_timeline_month_for_picture(&month, cx);
                            } else {
                                list_view.show_calendar_month_for_picture(&month, window, cx);
                            }
                        }
                        if let Some(week) = week {
                            list_view.show_calendar_week_for_picture(&week, window, cx);
                            list_view.scroll_calendar_week_first_item_for_picture(cx);
                        }
                        if new_row_form_open {
                            list_view.open_new_row(window, cx);
                        }
                    });
                });
            }
            Screen::Record { at, sheet, history } => {
                root.update(cx, |root, cx| {
                    root.open_sheet(at, cx);
                    if let Some(sheet_view) = root.sheet().cloned() {
                        sheet_view.update(cx, |sheet_view, cx| {
                            sheet_view.show(sheet, cx);
                            if let Some(history) = history {
                                sheet_view.preview_history(history.entries, history.more, cx);
                            }
                        });
                    }
                });
            }
            Screen::Page { id, page, day } => {
                root.update(cx, |root, cx| {
                    root.go_to(Place::Page(id), cx);
                    root.page().clone().update(cx, |page_view, cx| {
                        page_view.show_on_day(page, day.as_deref(), cx)
                    });
                });
            }
        }
    }
}
