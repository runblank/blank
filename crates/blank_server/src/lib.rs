//! The Blank server. It owns the workspace's database and answers the app over the Blank
//! protocol. The app starts it as a process of its own, and stops it by closing its
//! standard input.

mod backup;
mod boot;
mod calls;
mod commands;
mod door;
mod export;
mod files;
mod files_web;
mod limits;
mod local_copy;
pub mod machine;
mod mail;
pub mod mail_outlook;
mod mail_reader;
mod mail_readings;
mod mail_secrets;
mod manual;
mod mcp;
mod moving_in;
mod night_ai;
mod night_ai_run;
mod packing;
pub mod pass;
mod person;
mod private_file;
mod schedule;
mod scheduled;
mod shared;
mod sign_in;
mod store;
mod tools;
mod tried;
mod turns;
mod view;
mod whatsapp;
mod ws;

use std::{
    future::IntoFuture,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
    time::Duration,
};

use anyhow::Context;
use axum::{
    Router,
    routing::{any, post},
};
use blank_core::Turn;
use blank_db::{Database, DbConfig};
use blank_protocol::{Notice, SERVER_FLAG, WS_PATH};
use tokio::sync::{mpsc, oneshot};
use tracing_subscriber::EnvFilter;

use crate::shared::{KEPT_TURNS, Nudge, Shared};

/// How long work that is still under way gets to finish once the server stops.
const WIND_DOWN: Duration = Duration::from_secs(1);

/// How often the server looks whether a new day has begun.
const DAY_CHECK: Duration = Duration::from_secs(60);

/// Runs the server when the program was started with `--server`, and says how it ended.
/// `None` when it was not: the program goes on as itself.
pub fn run_if_asked() -> Option<ExitCode> {
    if std::env::args().nth(1).as_deref() != Some(SERVER_FLAG) {
        return None;
    }
    Some(match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("the Blank server stopped: {error:#}");
            ExitCode::FAILURE
        }
    })
}

/// Runs the server until the app closes its standard input.
fn run() -> anyhow::Result<()> {
    // Standard output carries one line for the app, so the log goes to standard error.
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("blank=info,warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let boot = boot::read()?;
    let preview = boot.preview.clone();
    let is_preview = preview.is_some();
    let config = boot::db_config(&boot);
    // A server that starts anew has carried on: the copy file a pack left goes.
    if let Ok(config) = &config {
        let _ = std::fs::remove_file(config.state_dir.join("moving.blank"));
    }
    // The workspace's folder, as an absolute path, for sessions with an AI to start in.
    let folder = config
        .as_ref()
        .ok()
        .map(|config| absolute(&config.state_dir));
    // The worker that runs the turns is told of work through this.
    let (nudges, nudged) = mpsc::unbounded_channel();
    let shared = Arc::new(Shared::new(
        boot.secret.clone(),
        boot.agent.clone(),
        boot.offered.clone(),
        nudges,
        if is_preview {
            None
        } else {
            boot.sign_in.clone()
        },
        folder.clone(),
        false,
    ));
    if is_preview {
        shared.mark_preview();
    }
    let app_gone = boot::watch_for_the_end()?;

    // Looking how the AI stands blocks, and must not happen on the runtime's own threads.
    // A preview server never looks for an AI.
    let looking = if is_preview {
        None
    } else {
        let shared = shared.clone();
        Some(
            std::thread::Builder::new()
                .name("blank-ai-look".to_string())
                .spawn(move || shared.look())
                .context("start the thread that looks at how the AI stands")?,
        )
    };

    // Starting the database blocks, and must not happen on the runtime's own threads.
    let starting = {
        let shared = shared.clone();
        let open_copy = boot.open_copy.clone();
        let open_copy_id = boot.open_copy_id.clone();
        let preview = preview.clone();
        std::thread::Builder::new()
            .name("blank-db-start".to_string())
            .spawn(move || {
                let started = match config {
                    Err(error) => Err(error),
                    Ok(config) => match preview {
                        Some(plan) => open_preview_workspace(config, plan),
                        None => open_local_workspace(
                            config,
                            open_copy.as_deref(),
                            open_copy_id.as_deref(),
                            &shared,
                        ),
                    },
                };
                shared.opened(started)
            })
            .context("start the thread that opens the workspace")?
    };

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("blank-server")
        .enable_all()
        .build()
        .context("start the server's runtime")?;
    if !is_preview {
        {
            let shared = shared.clone();
            runtime.spawn(async move { shared.refresh_at_start().await });
        }
        runtime.spawn(crate::mail::start_on_open(shared.clone()));
        runtime.spawn(crate::mail_readings::start_on_open(shared.clone()));
        runtime.spawn(crate::scheduled::work(shared.clone()));
        runtime.spawn(crate::whatsapp::library::came_in::start_on_open(
            shared.clone(),
        ));
        runtime.spawn(crate::whatsapp::outbox::start_on_open(shared.clone()));
        runtime.spawn(crate::whatsapp::send::lost::work(shared.clone()));
        runtime.spawn(crate::whatsapp::campaigns::going::work(shared.clone()));
        runtime.spawn(crate::whatsapp::payments::look::work(shared.clone()));
        runtime.spawn(crate::whatsapp::catalog::keeping::work(shared.clone()));
        runtime.spawn(crate::whatsapp::campaigns::chosen_by_meta::look::work(
            shared.clone(),
        ));
        runtime.spawn(crate::whatsapp::events::work(shared.clone()));
        runtime.spawn(crate::whatsapp::calls::work(shared.clone()));
        runtime.spawn(crate::whatsapp::fetch::work(shared.clone()));
    }
    let served = runtime.block_on(serve(shared.clone(), nudged, app_gone, folder));
    // The app is gone, so a look that is still under way ends the program it started.
    shared.stop_looking();
    // A set-up that is still under way gives up too, and its thread is waited for before
    // the workspace closes, so no installer and no sign-in is left running.
    shared.stop_set_up();
    shared.stop_mail();
    shared.end_file_turns();
    runtime.shutdown_timeout(WIND_DOWN);

    // The look at how the AI stands and a database that is still starting are waited for, so
    // that nothing either of them started is left running.
    if let Some(looking) = looking
        && looking.join().is_err()
    {
        tracing::error!("the thread that looks at how the AI stands broke down");
    }
    if starting.join().is_err() {
        tracing::error!("the thread that opens the workspace broke down");
    }
    shared.close();
    served
}

/// Asks a running machine's server for a copy and waits until it is in the store.
pub fn copy_command(settings_path: &Path) -> anyhow::Result<()> {
    commands::copy(settings_path)
}

/// Brings the newest whole copy back into an empty workspace folder.
pub fn restore_command(settings_path: &Path) -> anyhow::Result<()> {
    commands::restore(settings_path)
}

/// Runs the server as a machine, from a settings file, until the system asks it to stop.
pub fn run_machine(settings_path: &Path) -> anyhow::Result<()> {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("blank=info,warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    let settings = machine::read(settings_path)?;
    let recovery = crate::moving_in::recover(&settings.state_dir)?;
    blank_agent::run_as(settings.ai_user.as_deref());
    let config = DbConfig {
        install_dir: settings.install_dir.clone(),
        state_dir: settings.state_dir.clone(),
        person: None,
        on_machine: true,
        preview: false,
    };
    let folder = Some(absolute(&settings.state_dir));
    let (nudges, nudged) = mpsc::unbounded_channel();
    let mut shared = Shared::new(String::new(), None, None, nudges, None, folder, true);
    shared.run_as_machine(settings.passes, settings.workspace.clone());
    let shared = Arc::new(shared);
    let looking = {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("blank-ai-look".to_string())
            .spawn(move || shared.look())
            .context("start the thread that looks at how the AI stands")?
    };
    let starting = {
        let shared = shared.clone();
        let install_dir = settings.install_dir.clone();
        let state_dir = settings.state_dir.clone();
        std::thread::Builder::new()
            .name("blank-db-start".to_string())
            .spawn(move || {
                let started = match recovery {
                    None => open_workspace(config),
                    Some(meta) => {
                        let old_config = || DbConfig {
                            install_dir: install_dir.clone(),
                            state_dir: state_dir.clone(),
                            person: None,
                            on_machine: true,
                            preview: false,
                        };
                        let moved = open_workspace(old_config()).and_then(|(db, turns)| {
                            let account = blank_db::Account {
                                id: meta.sub.clone(),
                                email: Some(meta.email.clone()),
                                name: meta.name.clone(),
                            };
                            match db.block_on(db.set_owner(account)) {
                                Ok(()) => Ok((db, turns)),
                                Err(error) => {
                                    let _ = db.stop();
                                    Err(error)
                                }
                            }
                        });
                        match moved {
                            Ok((db, turns)) => {
                                if let Err(error) = crate::moving_in::opened(&state_dir, &meta) {
                                    tracing::error!(reason = %format!("{error:#}"), "the moved business could not be marked open");
                                }
                                shared.mark_backup_after_move();
                                Ok((db, turns))
                            }
                            Err(error) => {
                                tracing::warn!(reason = %format!("{error:#}"), "the moved business could not be opened; putting the empty one back");
                                if let Err(why) = crate::moving_in::rollback(&state_dir, &meta) {
                                    tracing::error!(reason = %format!("{why:#}"), "the empty workspace could not be put back");
                                }
                                open_workspace(old_config())
                            }
                        }
                    }
                };
                shared.opened(started)
            })
            .context("start the thread that opens the workspace")?
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("blank-server")
        .enable_all()
        .build()
        .context("start the server's runtime")?;
    runtime.spawn(crate::night_ai::work(
        shared.clone(),
        settings.state_dir.clone(),
        settings.ai_user.clone(),
    ));
    runtime.spawn(crate::mail::start_on_open(shared.clone()));
    runtime.spawn(crate::mail_readings::start_on_open(shared.clone()));
    runtime.spawn(crate::scheduled::work(shared.clone()));
    runtime.spawn(crate::whatsapp::library::came_in::start_on_open(
        shared.clone(),
    ));
    runtime.spawn(crate::whatsapp::outbox::start_on_open(shared.clone()));
    runtime.spawn(crate::whatsapp::send::lost::work(shared.clone()));
    runtime.spawn(crate::whatsapp::campaigns::going::work(shared.clone()));
    runtime.spawn(crate::whatsapp::payments::look::work(shared.clone()));
    runtime.spawn(crate::whatsapp::catalog::keeping::work(shared.clone()));
    runtime.spawn(crate::whatsapp::campaigns::chosen_by_meta::look::work(
        shared.clone(),
    ));
    runtime.spawn(crate::whatsapp::events::work(shared.clone()));
    runtime.spawn(crate::whatsapp::calls::work(shared.clone()));
    runtime.spawn(crate::whatsapp::fetch::work(shared.clone()));
    let served = runtime.block_on(machine::serve(
        shared.clone(),
        nudged,
        settings.listen,
        settings.service.clone(),
        settings.state_dir.clone(),
        settings.install_dir.clone(),
        settings.workspace.clone(),
    ));
    shared.stop_looking();
    shared.stop_set_up();
    shared.stop_mail();
    shared.end_file_turns();
    runtime.shutdown_timeout(WIND_DOWN);
    if looking.join().is_err() {
        tracing::error!("the thread that looks at how the AI stands broke down");
    }
    if starting.join().is_err() {
        tracing::error!("the thread that opens the workspace broke down");
    }
    shared.close();
    served
}

/// Opens this computer's workspace, first opening a copy in its place when the app asked
/// for one, and gives the workspace with what the copy's owner moved in.
fn open_local_workspace(
    config: DbConfig,
    open_copy: Option<&Path>,
    open_copy_id: Option<&str>,
    shared: &Arc<Shared>,
) -> anyhow::Result<(Database, Vec<Turn>)> {
    let state_dir = config.state_dir.clone();
    let install_dir = config.install_dir.clone();
    let old_config = || DbConfig {
        state_dir: state_dir.clone(),
        install_dir: install_dir.clone(),
        person: None,
        on_machine: false,
        preview: false,
    };
    match crate::local_copy::local_prepare(&state_dir, &install_dir, open_copy, open_copy_id) {
        crate::local_copy::LocalOpen::None | crate::local_copy::LocalOpen::Open => {
            open_workspace(config)
        }
        crate::local_copy::LocalOpen::Failed(code) => {
            shared.set_copy_problem(Some(code.to_string()));
            open_workspace(config)
        }
        crate::local_copy::LocalOpen::Broken(message) => Err(anyhow::anyhow!(message)),
        crate::local_copy::LocalOpen::Placed(meta) => {
            let moved = open_workspace(config).and_then(|(db, turns)| {
                if meta.sub.is_empty() {
                    return Ok((db, turns));
                }
                let account = blank_db::Account {
                    id: meta.sub.clone(),
                    email: (!meta.email.is_empty()).then(|| meta.email.clone()),
                    name: meta.name.clone(),
                };
                match db.block_on(db.set_owner(account)) {
                    Ok(()) => Ok((db, turns)),
                    Err(error) => {
                        let _ = db.stop();
                        Err(error)
                    }
                }
            });
            match moved {
                Ok((db, turns)) => {
                    if let Err(error) = crate::local_copy::opened_local(&state_dir, &meta) {
                        tracing::error!(
                            reason = %format!("{error:#}"),
                            "the copy could not be marked open or the old workspace put aside"
                        );
                    }
                    Ok((db, turns))
                }
                Err(error) => {
                    tracing::warn!(
                        reason = %format!("{error:#}"),
                        "the copied business could not be opened; putting the old one back"
                    );
                    match crate::moving_in::rollback_local(&state_dir, &meta) {
                        Ok(()) => {
                            shared.set_copy_problem(Some("failed".to_string()));
                            open_workspace(old_config())
                        }
                        Err(why) => {
                            tracing::error!(
                                reason = %format!("{why:#}"),
                                "the old workspace could not be put back"
                            );
                            Err(anyhow::anyhow!(
                                "the old workspace could not be put back: {why:#}"
                            ))
                        }
                    }
                }
            }
        }
    }
}

/// Opens a throwaway preview workspace: starts its empty database, applies each waiting
/// change in order with its rows, then the example rows. A refused change fails the open
/// with the reason; refused example rows are logged and the preview opens without them.
/// Blocks, and is not for the runtime's threads.
fn open_preview_workspace(
    config: DbConfig,
    plan: blank_protocol::SetupPreview,
) -> anyhow::Result<(Database, Vec<Turn>)> {
    let db = Database::start(config)?;
    let applied = db.block_on(async {
        for change in &plan.changes {
            if let Err(error) = db
                .apply_preview_change(change.up.clone(), change.rows.clone())
                .await
            {
                anyhow::bail!("{}: {error:#}", change.title);
            }
        }
        if let Some(examples) = &plan.examples
            && let Err(error) = db.apply_preview_rows(examples.clone()).await
        {
            tracing::warn!(
                reason = %format!("{error:#}"),
                "the preview's example rows were refused; opening without them"
            );
        }
        Ok(())
    });
    if let Err(error) = applied {
        let _ = db.stop();
        return Err(error);
    }
    Ok((db, Vec::new()))
}

/// Starts the workspace's database and reads the work asked of the AI. What an earlier run
/// left waiting or running is ended first, and is never run again. Actions with a time that
/// were running are looked after as well. Blocks, and is not for
/// the runtime's threads.
fn open_workspace(config: DbConfig) -> anyhow::Result<(Database, Vec<Turn>)> {
    let db = Database::start(config)?;
    let turns = db
        .block_on(async {
            let ended = db.end_unfinished_turns().await?;
            if ended > 0 {
                tracing::info!(ended, "ended the turns an earlier run left unfinished");
            }
            db.recover_actions().await?;
            db.turns(KEPT_TURNS).await
        })
        .context("read the work asked of the AI")?;
    Ok((db, turns))
}

/// A folder path made absolute against where Blank runs, when it is not one already.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Listens, tells the app where, and answers it until it is gone.
async fn serve(
    shared: Arc<Shared>,
    nudged: mpsc::UnboundedReceiver<Nudge>,
    app_gone: oneshot::Receiver<()>,
    folder: Option<PathBuf>,
) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .context("listen on this computer")?;
    let port = listener
        .local_addr()
        .context("read the port the server listens on")?
        .port();
    let routes = Router::new()
        .route(WS_PATH, any(ws::upgrade))
        .route(mcp::PATH, post(mcp::answer))
        .with_state(shared.clone());
    boot::say_ready(port)?;
    tracing::info!(port, "the Blank server is listening");

    if !shared.is_preview() {
        tokio::spawn(watch_the_day(shared.clone()));
        // Where a session with an AI reaches Blank's tools.
        let tools_url = format!("http://{}:{port}{}", Ipv4Addr::LOCALHOST, mcp::PATH);
        shared.set_tools_url(tools_url.clone());
        tokio::spawn(turns::work(shared.clone(), nudged, tools_url, folder));
    }
    tokio::select! {
        served = axum::serve(listener, routes).into_future() => served.context("serve the app"),
        // The app closed the server's standard input, or it died. Either way it is gone.
        _ = app_gone => {
            tracing::info!("the app is gone, stopping");
            Ok(())
        }
    }
}

/// Tells the app when a new day has begun: at midnight, or when the computer wakes on a
/// later day. The app then reads Today again, and is told the new day.
pub(crate) async fn watch_the_day(shared: Arc<Shared>) {
    loop {
        tokio::time::sleep(DAY_CHECK).await;
        let Some(db) = shared.database() else {
            continue;
        };
        // A day that cannot be read now is asked for again in a minute.
        let Ok(day) = db.day().await else {
            continue;
        };
        if shared.is_new_day(&day) {
            tracing::info!("a new day has begun");
            shared.tell(Notice::Changed);
        }
    }
}
