//! Keeps Blank in step with the computer's reduced-motion setting.
//!
//! The setting is read when the app starts and again whenever a Blank window
//! becomes active. On macOS it comes from `NSWorkspace`. Other computers have
//! no setting read here, so their app keeps the value it already has.

use std::cell::RefCell;
use std::collections::HashSet;

use gpui::{App, BorrowAppContext, Global, WindowId};

use crate::app::BlankWindow;

#[derive(Default)]
struct Watched(RefCell<HashSet<WindowId>>);

impl Global for Watched {}

/// The computer's own reduced-motion setting, when this computer can be asked.
fn system_setting() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        use objc2::msg_send;
        use objc2_app_kit::NSWorkspace;

        let workspace = NSWorkspace::sharedWorkspace();
        #[expect(
            unsafe_code,
            reason = "AppKit reads the accessibility preference through an unsafe call"
        )]
        // SAFETY: `workspace` is the live shared NSWorkspace and the method
        // takes no arguments and returns a BOOL.
        let reduce_motion: bool =
            unsafe { msg_send![&*workspace, accessibilityDisplayShouldReduceMotion] };
        Some(reduce_motion)
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Copies the computer's setting into `cx`.
///
/// When the computer cannot be asked, the value is left as it is.
pub fn apply(cx: &mut App) {
    if let Some(reduce_motion) = system_setting() {
        cx.set_reduce_motion(reduce_motion);
    }
}

/// Applies the setting now and watches every open Blank window for activation.
pub fn start(cx: &mut App) {
    if !cx.has_global::<Watched>() {
        cx.set_global(Watched::default());
    }
    apply(cx);
    watch(cx);
}

/// Watches any Blank window not watched yet for activation, re-reading the
/// computer's setting each time it comes to the front.
pub fn watch(cx: &mut App) {
    for handle in cx.windows() {
        let window_id = handle.window_id();
        let already_watched =
            cx.update_global::<Watched, _>(|watched, _| !watched.0.borrow_mut().insert(window_id));
        if already_watched {
            continue;
        }
        let Some(window) = handle.downcast::<BlankWindow>() else {
            continue;
        };
        let _ = window.update(cx, |_, window, cx| {
            cx.observe_window_activation(window, |_, window, cx| {
                if window.is_window_active() {
                    apply(cx);
                }
            })
            .detach();
        });
    }
}
