//! The throwaway preview workspace the Ready screen shows in its pane.

use std::path::{Path, PathBuf};
use std::time::Duration;

use blank_core::{Place, TurnState};
use blank_protocol::SetupPreview as PreviewPlan;
use gpui::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, Subscription, Task, Window, WindowId,
};

use crate::app::BlankWindow;
use crate::store::{FirstRunStep, Phase, Store};

/// How often an opening preview store is looked at while it opens.
const OPEN_CHECK: Duration = Duration::from_millis(20);

/// What the Ready screen's pane shows.
#[derive(Clone)]
pub enum SetupPane {
    /// The preview workspace is still being opened.
    Opening,
    /// The preview workspace is open in the window.
    Open(Entity<BlankWindow>),
    /// The preview workspace could not be opened. Approve still works.
    NotOpened,
}

/// Where the preview pane stands.
enum PaneState {
    /// No preview is shown.
    Opening,
    /// A preview is shown.
    Open {
        /// The inner window on the preview store.
        window: Entity<BlankWindow>,
        /// The throwaway preview store.
        store: Entity<Store>,
        /// The preview's own folder on the computer.
        folder: PathBuf,
    },
    /// The last try to open a preview failed.
    NotOpened,
}

/// A preview that is being opened beside the one shown.
struct Opening {
    /// The opening this belongs to.
    attempt: u64,
    /// The preview store, once it was made.
    store: Option<Entity<Store>>,
    /// The preview folder it was given.
    folder: Option<PathBuf>,
}

/// The entity the outer window owns that opens, swaps and closes the throwaway preview
/// workspace.
pub struct SetupPreview {
    /// What the pane shows now.
    pane: PaneState,
    /// The outer window showing the pane.
    parent: Option<AnyWindowHandle>,
    /// The id of the outer window showing the pane.
    parent_id: Option<WindowId>,
    /// The real store whose waiting setup is previewed.
    source: Option<Entity<Store>>,
    /// Whether the first run is on the Ready step.
    ready: bool,
    /// Whether the waiting setup may be asked for now: no turn runs and nothing is being
    /// approved.
    can_check: bool,
    /// The plan the shown or opening preview was made from.
    seen_plan: Option<PreviewPlan>,
    /// The preview being opened beside the shown one, when one is.
    opening: Option<Opening>,
    /// The task opening the next preview. Dropping it stops the wait.
    opening_task: Option<Task<()>>,
    /// The task asking what the waiting setup is made from.
    checking_task: Option<Task<()>>,
    /// Whether another look at the waiting setup is wanted after the current one.
    check_again: bool,
    /// The number of the preview being opened or shown; older tasks pass it over.
    attempt: u64,
    /// The next number to give a preview folder.
    next_folder: u64,
    /// Closes this preview when the app quits.
    _quit: Subscription,
    /// Closes this preview when its outer window closes.
    _closed: Subscription,
}

impl SetupPreview {
    /// Makes an entity with no preview open yet.
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let weak = cx.weak_entity();
        let quit = cx.on_app_quit(move |preview, cx| {
            preview.close_now(cx);
            async {}
        });
        let closed = cx.on_window_closed(move |cx, window_id| {
            weak.update(cx, |preview, cx| {
                if preview.parent_id == Some(window_id) {
                    preview.close_now(cx);
                }
            })
            .ok();
        });
        Self {
            pane: PaneState::Opening,
            parent: None,
            parent_id: None,
            source: None,
            ready: false,
            can_check: false,
            seen_plan: None,
            opening: None,
            opening_task: None,
            checking_task: None,
            check_again: false,
            attempt: 0,
            next_folder: 0,
            _quit: quit,
            _closed: closed,
        }
    }

    /// What the outer window draws in its pane.
    pub fn pane(&self) -> SetupPane {
        match &self.pane {
            PaneState::Opening => SetupPane::Opening,
            PaneState::Open { window, .. } => SetupPane::Open(window.clone()),
            PaneState::NotOpened => SetupPane::NotOpened,
        }
    }

    /// Takes how the first run stands now and opens, swaps or closes the preview.
    pub(crate) fn refresh(
        &mut self,
        step: Option<FirstRunStep>,
        store: &Entity<Store>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = window.window_handle();
        self.parent_id = Some(handle.window_id());
        self.parent = Some(handle);
        if step != Some(FirstRunStep::Ready) {
            self.shut(cx);
            return;
        }
        self.source = Some(store.clone());
        self.ready = true;
        let can_check = {
            let store = store.read(cx);
            let running = store
                .turns()
                .last()
                .is_some_and(|turn| matches!(turn.state, TurnState::Queued | TurnState::Running));
            !running && !store.is_changing_setup() && !store.is_approving_all()
        };
        self.can_check = can_check;
        if can_check {
            if self.checking_task.is_some() {
                self.check_again = true;
            } else {
                self.start_check(cx);
            }
        } else {
            self.check_again = false;
        }
    }

    /// Asks the real server what the waiting setup is made from.
    fn start_check(&mut self, cx: &mut Context<Self>) {
        if !self.ready || !self.can_check || self.checking_task.is_some() {
            return;
        }
        let Some(source) = self.source.clone() else {
            return;
        };
        let Some(asked) = source.read(cx).setup_preview(cx) else {
            tracing::error!("the setup preview could not be asked for: the workspace is not open");
            self.fail(cx);
            return;
        };
        self.checking_task = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |preview, cx| preview.checked(result, cx))
                .ok();
        }));
    }

    /// Takes the answer to asking what the waiting setup is made from.
    fn checked(&mut self, result: anyhow::Result<PreviewPlan>, cx: &mut Context<Self>) {
        self.checking_task = None;
        if !self.ready {
            return;
        }
        match result {
            Ok(plan) => {
                if self.can_check
                    && !plan.changes.is_empty()
                    && self.seen_plan.as_ref() != Some(&plan)
                {
                    self.open_plan(plan, cx);
                }
            }
            Err(error) => {
                tracing::error!(
                    reason = %format!("{error:#}"),
                    "the setup preview could not be asked for"
                );
                self.fail(cx);
                return;
            }
        }
        if self.check_again && self.ready && self.can_check && self.checking_task.is_none() {
            self.check_again = false;
            self.start_check(cx);
        } else {
            self.check_again = false;
        }
    }

    /// Opens a preview on `plan`, beside the one shown.
    fn open_plan(&mut self, plan: PreviewPlan, cx: &mut Context<Self>) {
        let Some(parent) = self.parent else {
            tracing::error!("the setup preview has no outer window to open in");
            self.fail(cx);
            return;
        };
        self.opening_task = None;
        if let Some(older) = self.opening.take() {
            self.close_resources(older.store, older.folder, cx);
        }
        self.seen_plan = Some(plan.clone());
        self.attempt += 1;
        let attempt = self.attempt;
        let folder = match create_preview_folder(&mut self.next_folder) {
            Ok(folder) => folder,
            Err(error) => {
                tracing::error!(
                    reason = %format!("{error:#}"),
                    "the setup preview's folder could not be made"
                );
                self.fail(cx);
                return;
            }
        };
        self.opening = Some(Opening {
            attempt,
            store: None,
            folder: Some(folder.clone()),
        });
        if !matches!(self.pane, PaneState::Open { .. } | PaneState::Opening) {
            self.pane = PaneState::Opening;
            cx.notify();
        }
        let task = cx.spawn(async move |this, cx| {
            let made = this.update(cx, |preview, cx| {
                if preview.attempt != attempt {
                    return None;
                }
                let store = Store::open_preview(plan.clone(), folder.clone(), cx);
                if let Some(opening) = preview.opening.as_mut()
                    && opening.attempt == attempt
                {
                    opening.store = Some(store.clone());
                }
                Some(store)
            });
            let Ok(Some(store)) = made else {
                return;
            };
            loop {
                let state = this.update(cx, |preview, cx| {
                    if preview.attempt != attempt {
                        return Some(StoreState::Stale);
                    }
                    match store.read(cx).phase() {
                        Phase::Open => Some(StoreState::Open),
                        Phase::Failed(reason) => Some(StoreState::Failed(reason.clone())),
                        Phase::Opening | Phase::Restarting => None,
                    }
                });
                match state {
                    Ok(Some(StoreState::Open)) => break,
                    Ok(Some(StoreState::Failed(reason))) => {
                        tracing::error!(
                            reason = %reason,
                            "the setup preview workspace could not be opened"
                        );
                        this.update(cx, |preview, cx| preview.failed_attempt(attempt, cx))
                            .ok();
                        return;
                    }
                    Ok(Some(StoreState::Stale)) | Err(_) => return,
                    Ok(None) => {}
                }
                cx.background_executor().timer(OPEN_CHECK).await;
            }
            let place = match this.update(cx, |preview, cx| {
                if preview.attempt != attempt {
                    return None;
                }
                Some(preview.place_for(&store, cx))
            }) {
                Ok(Some(place)) => place,
                _ => return,
            };
            let built = parent.update(cx, |_outer, window, cx| {
                cx.new(|cx| BlankWindow::for_preview(store.clone(), place, window, cx))
            });
            let window = match built {
                Ok(window) => window,
                Err(error) => {
                    tracing::error!(
                        reason = %format!("{error:#}"),
                        "the setup preview window could not be made"
                    );
                    this.update(cx, |preview, cx| preview.failed_attempt(attempt, cx))
                        .ok();
                    return;
                }
            };
            this.update(cx, |preview, cx| {
                preview.opened(attempt, store, folder, window, cx)
            })
            .ok();
        });
        self.opening_task = Some(task);
    }

    /// Where the inner window opens: on a list or page new in this preview, else where the
    /// shown one was when it is still there, else on its first list. The first preview opens
    /// on its first list.
    fn place_for(&self, new_store: &Entity<Store>, cx: &App) -> Option<Place> {
        let new_store = new_store.read(cx);
        let first = || {
            if let Some(list) = new_store.lists().first() {
                Some(Place::List(list.id.clone()))
            } else {
                new_store
                    .page_summaries()
                    .first()
                    .map(|page| Place::Page(page.id.clone()))
            }
        };
        let PaneState::Open { window, store, .. } = &self.pane else {
            return first();
        };
        let place = window.read(cx).place();
        let old_store = store.read(cx);
        if let Some(list) = new_store
            .lists()
            .iter()
            .find(|list| !old_store.lists().iter().any(|old| old.id == list.id))
        {
            return Some(Place::List(list.id.clone()));
        }
        if let Some(page) = new_store.page_summaries().iter().find(|page| {
            !old_store
                .page_summaries()
                .iter()
                .any(|old| old.id == page.id)
        }) {
            return Some(Place::Page(page.id.clone()));
        }
        let exists = match &place {
            Place::Today | Place::Scheduled => true,
            Place::List(id) => new_store.lists().iter().any(|list| &list.id == id),
            Place::Page(id) => new_store.page_summaries().iter().any(|page| &page.id == id),
        };
        if exists {
            return Some(place);
        }
        first()
    }

    /// Takes a preview that opened: swaps it in and closes the one it replaces.
    fn opened(
        &mut self,
        attempt: u64,
        store: Entity<Store>,
        folder: PathBuf,
        window: Entity<BlankWindow>,
        cx: &mut Context<Self>,
    ) {
        if attempt != self.attempt {
            self.close_resources(Some(store), Some(folder), cx);
            return;
        }
        self.opening_task = None;
        self.opening = None;
        let old = std::mem::replace(
            &mut self.pane,
            PaneState::Open {
                window,
                store,
                folder,
            },
        );
        if let PaneState::Open {
            window,
            store,
            folder,
        } = old
        {
            drop(window);
            self.close_resources(Some(store), Some(folder), cx);
        }
        cx.notify();
    }

    /// Takes a preview that could not be opened.
    fn failed_attempt(&mut self, attempt: u64, cx: &mut Context<Self>) {
        if attempt == self.attempt {
            self.fail(cx);
        }
    }

    /// Shows that the preview could not be opened, closing what was open.
    fn fail(&mut self, cx: &mut Context<Self>) {
        self.attempt += 1;
        self.opening_task = None;
        self.checking_task = None;
        self.check_again = false;
        if let Some(opening) = self.opening.take() {
            self.close_resources(opening.store, opening.folder, cx);
        }
        let old = std::mem::replace(&mut self.pane, PaneState::NotOpened);
        if let PaneState::Open {
            window,
            store,
            folder,
        } = old
        {
            drop(window);
            self.close_resources(Some(store), Some(folder), cx);
        }
        cx.notify();
    }

    /// Closes the preview when the first run is no longer on Ready.
    fn shut(&mut self, cx: &mut Context<Self>) {
        let clean = self.seen_plan.is_none()
            && self.opening.is_none()
            && self.checking_task.is_none()
            && self.opening_task.is_none()
            && matches!(self.pane, PaneState::Opening);
        self.ready = false;
        self.can_check = false;
        self.source = None;
        if clean {
            return;
        }
        self.attempt += 1;
        self.opening_task = None;
        self.checking_task = None;
        self.check_again = false;
        if let Some(opening) = self.opening.take() {
            self.close_resources(opening.store, opening.folder, cx);
        }
        let old = std::mem::replace(&mut self.pane, PaneState::Opening);
        if let PaneState::Open {
            window,
            store,
            folder,
        } = old
        {
            drop(window);
            self.close_resources(Some(store), Some(folder), cx);
        }
        self.seen_plan = None;
        cx.notify();
    }

    /// Closes the preview and waits, off the window's thread, for its server to stop and its
    /// folder to go. Used when the outer window or the app closes.
    fn close_now(&mut self, cx: &mut Context<Self>) {
        self.ready = false;
        self.can_check = false;
        self.source = None;
        self.check_again = false;
        self.attempt += 1;
        self.opening_task = None;
        self.checking_task = None;
        let mut resources = Vec::new();
        if let Some(opening) = self.opening.take() {
            resources.push((opening.store, opening.folder));
        }
        let old = std::mem::replace(&mut self.pane, PaneState::Opening);
        if let PaneState::Open {
            window,
            store,
            folder,
        } = old
        {
            drop(window);
            resources.push((Some(store), Some(folder)));
        }
        self.seen_plan = None;
        let mut closers = Vec::new();
        let mut folders = Vec::new();
        for (store, folder) in resources {
            if let Some(store) = store {
                closers.push(store.update(cx, |store, _| store.take_closer()));
            }
            if let Some(folder) = folder {
                folders.push(folder);
            }
        }
        if !closers.is_empty() || !folders.is_empty() {
            let closing = std::thread::Builder::new()
                .name("blank-preview-close".to_string())
                .spawn(move || {
                    for closer in closers {
                        closer.stop();
                    }
                    for folder in folders {
                        remove_preview_folder(&folder);
                    }
                });
            match closing {
                Ok(worker) => {
                    let _ = worker.join();
                }
                Err(error) => {
                    tracing::error!(reason = %error, "the thread closing the preview could not start");
                }
            }
        }
        cx.notify();
    }

    /// Stops a preview store off the window's thread and removes its folder after it stopped.
    fn close_resources(
        &mut self,
        store: Option<Entity<Store>>,
        folder: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let closer = store.map(|store| store.update(cx, |store, _| store.take_closer()));
        if closer.is_none() && folder.is_none() {
            return;
        }
        cx.background_spawn(async move {
            if let Some(closer) = closer {
                closer.stop();
            }
            if let Some(folder) = folder {
                remove_preview_folder(&folder);
            }
        })
        .detach();
    }
}

/// What looking at the opening preview store found.
enum StoreState {
    /// The workspace is open and its lists were read.
    Open,
    /// The workspace failed to open, with the reason.
    Failed(String),
    /// A newer attempt took the place of this one.
    Stale,
}

/// Makes a new folder for a preview in the computer's temporary folder.
fn create_preview_folder(next: &mut u64) -> anyhow::Result<PathBuf> {
    let base = std::env::temp_dir();
    let pid = std::process::id();
    loop {
        *next += 1;
        let folder = base.join(format!("blank-preview-{pid}-{}", *next));
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(anyhow::Error::new(error).context(format!("make {}", folder.display())));
            }
        }
    }
}

/// Removes a preview folder this process made, and nothing else.
fn remove_preview_folder(folder: &Path) {
    let name = folder
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let ours = folder.parent() == Some(std::env::temp_dir().as_path())
        && name.starts_with(&format!("blank-preview-{}-", std::process::id()));
    if !ours {
        tracing::warn!(
            folder = %folder.display(),
            "refusing to remove a folder that is not a preview this process made"
        );
        return;
    }
    match std::fs::remove_dir_all(folder) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(
                folder = %folder.display(),
                reason = %error,
                "the preview folder could not be removed"
            );
        }
    }
}
