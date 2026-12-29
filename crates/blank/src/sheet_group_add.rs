//! Adding a row to a group of a sheet by hand, using the list's own new-row form.

use std::{
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    time::{Duration, Instant},
};

use blank_core::{FieldSpec, GroupAdd, Json, JsonMap, ListPage, Origin, SheetGroup, SheetRow};
use blank_theme::ActiveTheme;
use blank_ui::motion;
use blank_ui::sizes::CORNER_SMALL;
use blank_ui::{TextStyles, ToastTone};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, IntoElement, Subscription, Window, div, prelude::*,
    px,
};

use crate::actions::FormActivate;
use crate::list_form::{FormEvent, NewRowForm};
use crate::sheet::{SheetEvent, SheetView};

/// The number that names a group row apart from another row with the same value.
pub(crate) fn group_row_identity(group: &str, row: &SheetRow) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    group.hash(&mut hasher);
    match &row.opens {
        Some(opens) => {
            opens.kind.hash(&mut hasher);
            opens.key.hash(&mut hasher);
        }
        None => {
            row.name.hash(&mut hasher);
            row.detail.hash(&mut hasher);
            row.amount.hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The stable number of one group row, telling equal rows apart by their place among them.
pub(crate) fn group_row_key(group: &str, row: &SheetRow, occurrence: usize) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    group_row_identity(group, row).hash(&mut hasher);
    occurrence.hash(&mut hasher);
    hasher.finish()
}

/// The stable numbers of a group's rows, in order.
fn group_row_keys(group: &SheetGroup) -> Vec<u64> {
    let mut seen = HashMap::new();
    group
        .rows
        .iter()
        .map(|row| {
            let base = group_row_identity(&group.name, row);
            let occurrence = seen.entry(base).or_insert(0usize);
            let key = group_row_key(&group.name, row, *occurrence);
            *occurrence += 1;
            key
        })
        .collect()
}

/// What a sheet's group rows are doing, each group in its own glide space.
#[derive(Default)]
pub(crate) struct GroupMotion {
    /// One space for each group, by its place among the sheet's groups.
    pub(crate) spaces: Vec<motion::GlideSpace>,
    /// Rows that just appeared, by key number, and when they did.
    pub(crate) entering: HashMap<u64, Instant>,
    /// Whether the next drawing puts every row straight at its place.
    pub(crate) snap: bool,
}

impl GroupMotion {
    /// Drops rows old enough to have finished their new-row mark.
    pub(crate) fn prune(&mut self, now: Instant) {
        let keep = motion::LIT + Duration::from_millis(60);
        self.entering
            .retain(|_, at| now.saturating_duration_since(*at) < keep);
    }
}

/// The message a line under a group gives when its form could not be opened.
const COULD_NOT_OPEN: &str = "Blank could not open this form.";

/// One group's new-row form open in place on a sheet.
struct OpenGroupForm {
    /// Which group's line the form replaced.
    group: usize,
    /// The list's own form for a new row.
    form: Entity<NewRowForm>,
    /// Keeps the form's events coming.
    _events: Subscription,
}

/// What the groups of a sheet offer for adding a row by hand.
pub struct SheetGroupAdd {
    /// The tab stop of each group's `New` line.
    handles: Vec<FocusHandle>,
    /// The group whose list page is being read right now.
    loading: Option<usize>,
    /// The group whose form could not be opened, and the sentence its line shows.
    error: Option<(usize, String)>,
    /// Counts the reads asked for, so an old answer is left out.
    seq: u64,
    /// The open new-row form, if one is open.
    open: Option<OpenGroupForm>,
    /// How the group rows move.
    pub(crate) motion: GroupMotion,
}

impl Default for SheetGroupAdd {
    fn default() -> Self {
        Self::new()
    }
}

impl SheetGroupAdd {
    /// A sheet with no group forms shown yet.
    pub fn new() -> Self {
        Self {
            handles: Vec::new(),
            loading: None,
            error: None,
            seq: 0,
            open: None,
            motion: GroupMotion::default(),
        }
    }

    /// Notes which group rows are new and keeps the rest of the motion as it was.
    pub(crate) fn note_rows(
        &mut self,
        old: Option<&[SheetGroup]>,
        new: &[SheetGroup],
        now: Instant,
    ) {
        let keys = |groups: &[SheetGroup]| -> HashSet<u64> {
            groups.iter().flat_map(group_row_keys).collect()
        };
        let new_keys = keys(new);
        match old {
            Some(old) => {
                let old_keys = keys(old);
                self.motion.entering.retain(|key, _| new_keys.contains(key));
                for key in new_keys.difference(&old_keys) {
                    self.motion.entering.entry(*key).or_insert(now);
                }
            }
            None => {
                self.motion.entering.clear();
                self.motion.snap = true;
            }
        }
    }

    /// Takes the groups the sheet has now.
    pub fn sync(&mut self, groups: &[SheetGroup], cx: &mut Context<SheetView>) {
        while self.handles.len() < groups.len() {
            self.handles.push(cx.focus_handle().tab_stop(true));
        }
        self.handles.truncate(groups.len());
        while self.motion.spaces.len() < groups.len() {
            self.motion.spaces.push(motion::GlideSpace::new());
        }
        self.motion.spaces.truncate(groups.len());
        if let Some(open) = &self.open
            && groups
                .get(open.group)
                .is_none_or(|group| group.add.is_none())
        {
            self.open = None;
        }
        if self
            .loading
            .is_some_and(|index| groups.get(index).is_none_or(|group| group.add.is_none()))
        {
            self.loading = None;
            self.seq = self.seq.wrapping_add(1);
        }
        if self
            .error
            .as_ref()
            .is_some_and(|(index, _)| groups.get(*index).is_none_or(|group| group.add.is_none()))
        {
            self.error = None;
        }
    }

    /// Closes the open group form without adding anything.
    pub(crate) fn close_group_form(&mut self, cx: &mut Context<SheetView>) {
        if self.open.take().is_some() {
            self.motion.snap = false;
            cx.notify();
        }
    }

    /// Draws a group's footer: its `New` line, an error or the open form.
    pub(crate) fn render_footer(
        &self,
        group_index: usize,
        cx: &mut Context<SheetView>,
    ) -> Option<AnyElement> {
        if let Some(open) = &self.open
            && open.group == group_index
        {
            return Some(
                div()
                    .flex_none()
                    .child(
                        motion::Appear::new(
                            "sheet-group-form-appear",
                            div().child(open.form.clone()),
                        )
                        .from(motion::Side::Above)
                        .distance(6.0)
                        .duration(motion::OPEN),
                    )
                    .into_any_element(),
            );
        }
        let colors = cx.theme().colors;
        if let Some((index, message)) = &self.error
            && *index == group_index
        {
            return Some(
                div()
                    .id(("sheet-group-add-error", group_index))
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(31.0))
                    .text_meta()
                    .text_color(colors.bad)
                    .child(message.clone())
                    .into_any_element(),
            );
        }
        let loading = self.loading == Some(group_index);
        let mut line = div()
            .id(("sheet-group-new", group_index))
            .flex_none()
            .flex()
            .items_center()
            .h(px(31.0))
            .border_b_1()
            .border_color(colors.line)
            .text_body();
        if loading {
            return Some(line.text_color(colors.off).child("New").into_any_element());
        }
        line = line
            .text_strong()
            .text_color(colors.ink)
            .rounded(px(CORNER_SMALL))
            .cursor_pointer()
            .hover(move |style| style.bg(colors.fill));
        if let Some(handle) = self.handles.get(group_index) {
            line = line
                .track_focus(handle)
                .key_context("SheetAction")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_group_new_row(group_index, window, cx)
                }))
                .on_action(cx.listener(move |this, _: &FormActivate, window, cx| {
                    this.open_group_new_row(group_index, window, cx)
                }));
        }
        Some(line.child("New").into_any_element())
    }
}

impl SheetView {
    /// Opens a group's new-row form without a server, for pictures.
    pub fn preview_open_group_form(
        &mut self,
        group_index: usize,
        table: &str,
        fields: Vec<(String, FieldSpec)>,
        layout: Option<Json>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self
            .shown()
            .and_then(|sheet| sheet.groups.get(group_index))
            .and_then(|group| group.add.as_ref())
            .map(|add| add.list.clone())
            .unwrap_or_default();
        let origin = Origin::List { list };
        let form = cx.new(|cx| match layout {
            Some(layout) => NewRowForm::new_with_layout(
                window,
                origin,
                table.to_string(),
                fields,
                layout,
                None,
                cx,
            ),
            None => NewRowForm::new(window, origin, table.to_string(), fields, None, cx),
        });
        let events = cx.subscribe(&form, |_: &mut SheetView, _, _: &FormEvent, _| {});
        self.group_add.open = Some(OpenGroupForm {
            group: group_index,
            form,
            _events: events,
        });
        self.group_add.loading = None;
        self.group_add.error = None;
        self.group_add.motion.snap = true;
        cx.notify();
    }

    /// Fills one field of the open group form, for pictures.
    pub fn preview_fill_group(&mut self, column: &str, value: &str, cx: &mut Context<Self>) {
        if let Some(open) = self.group_add.open.as_ref() {
            let form = open.form.clone();
            form.update(cx, |form, cx| form.fill_for_scene(column, value, cx));
        }
    }
}

impl SheetView {
    /// Starts reading the list a group adds to, to open its new-row form.
    pub(crate) fn open_group_new_row(
        &mut self,
        group_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.actions.is_running() {
            return;
        }
        let Some(add) = self
            .shown()
            .and_then(|sheet| sheet.groups.get(group_index))
            .and_then(|group| group.add.clone())
        else {
            return;
        };
        let Some(store) = self.store_handle() else {
            self.group_add.error = Some((group_index, COULD_NOT_OPEN.to_string()));
            cx.notify();
            return;
        };
        if self.sheet_origin().is_none() {
            self.group_add.error = Some((group_index, COULD_NOT_OPEN.to_string()));
            cx.notify();
            return;
        }
        self.close_action_form(cx);
        if self.group_add.open.take().is_some() {
            self.group_add.motion.snap = false;
        }
        self.group_add.error = None;
        self.group_add.loading = Some(group_index);
        self.group_add.seq = self.group_add.seq.wrapping_add(1);
        let seq = self.group_add.seq;
        cx.notify();
        let _ = window;
        let Some(task) = store.read(cx).list_page(&add.list, None, 1, 0, cx) else {
            self.group_add.loading = None;
            self.group_add.error = Some((group_index, COULD_NOT_OPEN.to_string()));
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            if result.is_err() {
                tracing::warn!(list = %add.list, "a group's list could not be read for a new row");
            }
            this.update_in(cx, |this, window, cx| {
                this.group_read_done(seq, group_index, add, result, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Takes the list's page and opens its new-row form under the group, or says why not.
    fn group_read_done(
        &mut self,
        seq: u64,
        group_index: usize,
        add: GroupAdd,
        result: anyhow::Result<ListPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.group_add.seq != seq || self.group_add.loading != Some(group_index) {
            return;
        }
        self.group_add.loading = None;
        let failed = || (group_index, COULD_NOT_OPEN.to_string());
        let Ok(page) = result else {
            self.group_add.error = Some(failed());
            cx.notify();
            return;
        };
        let layout = page.columns.iter().find_map(|column| column.form.clone());
        let Some(edit) = page.edit.filter(|edit| edit.can_add) else {
            self.group_add.error = Some(failed());
            cx.notify();
            return;
        };
        let Some(store) = self.store_handle() else {
            self.group_add.error = Some(failed());
            cx.notify();
            return;
        };
        let Some(at) = self.sheet_origin() else {
            self.group_add.error = Some(failed());
            cx.notify();
            return;
        };
        let fixed = match &add.set {
            Json::Object(set) => set.clone(),
            _ => JsonMap::new(),
        };
        let mut fields: Vec<(String, FieldSpec)> = Vec::new();
        for (index, column) in page.columns.iter().enumerate() {
            let Some(spec) = edit.fields.get(index).and_then(|field| field.as_ref()) else {
                continue;
            };
            if fixed.contains_key(&spec.column) {
                continue;
            }
            fields.push((column.name.clone(), spec.clone()));
        }
        let list = add.list.clone();
        let form = cx.new(|cx| {
            let form = match layout {
                Some(layout) => NewRowForm::new_with_layout(
                    window,
                    Origin::Sheet { at },
                    edit.table,
                    fields,
                    layout,
                    Some(store),
                    cx,
                ),
                None => NewRowForm::new(
                    window,
                    Origin::Sheet { at },
                    edit.table,
                    fields,
                    Some(store),
                    cx,
                ),
            };
            form.with_options_origin(Origin::List { list })
                .with_fixed(fixed)
        });
        let events =
            cx.subscribe(
                &form,
                |this: &mut SheetView, _, event: &FormEvent, cx| match event {
                    FormEvent::Added { change } => {
                        this.group_add.open = None;
                        this.group_add.motion.snap = false;
                        cx.emit(SheetEvent::Told {
                            words: "Added".to_string(),
                            tone: ToastTone::Good,
                            undo: *change,
                        });
                        cx.notify();
                    }
                    FormEvent::Closed => {
                        this.group_add.open = None;
                        this.group_add.motion.snap = false;
                        cx.notify();
                    }
                },
            );
        self.group_add.open = Some(OpenGroupForm {
            group: group_index,
            form,
            _events: events,
        });
        self.group_add.motion.snap = true;
        cx.notify();
    }
}
