//! A business moving into a machine: the bytes arrive in a private folder beside the
//! workspace until they are unpacked and put in its place.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use crate::shared::Shared;
use axum::Router;

/// The folder beside the workspace where one move is kept.
pub(crate) struct Moving {
    #[allow(dead_code)]
    pub(crate) shared: Arc<Shared>,
    #[allow(dead_code)]
    pub(crate) state_dir: PathBuf,
    #[allow(dead_code)]
    pub(crate) install_dir: PathBuf,
    #[allow(dead_code)]
    pub(crate) moving_dir: PathBuf,
    #[allow(dead_code)]
    pub(crate) control: Mutex<()>,
}

impl Moving {
    pub(crate) fn new(shared: Arc<Shared>, state_dir: PathBuf, install_dir: PathBuf) -> Moving {
        let mut raw = state_dir.as_os_str().to_os_string();
        raw.push(".moving");
        Moving {
            shared,
            state_dir,
            install_dir,
            moving_dir: PathBuf::from(raw),
            control: Mutex::new(()),
        }
    }
}

/// The routes for a business moving in.
pub(crate) fn routes(_moving: Arc<Moving>) -> Router<Arc<Shared>> {
    Router::new()
}
