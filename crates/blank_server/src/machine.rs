//! The settings file a machine's server reads when it starts.

use std::{
    collections::HashMap,
    fs::File,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Mutex,
};
use std::{future::IntoFuture, net::Ipv4Addr, sync::Arc};

use anyhow::{Context, bail};
use axum::{
    Router,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
    routing::{any, get, post},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use blank_protocol::{PROTOCOL_VERSION, WS_PATH};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;

use crate::{
    boot, mcp,
    pass::{self, Claims},
    shared::{Nudge, Shared},
    turns, watch_the_day, ws,
};

/// What a machine's server needs to start.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The address the public listener binds.
    pub listen: SocketAddr,
    /// This workspace's own folder.
    pub state_dir: PathBuf,
    /// Where the database's programs are kept.
    pub install_dir: PathBuf,
    /// The workspace's id.
    pub workspace: String,
    /// Who signs passes for this machine, and its public keys.
    pub passes: Passes,
    /// The service the machine talks to, when it has one.
    pub service: Option<Service>,
    /// The login the AI runs as, when it is named.
    pub ai_user: Option<String>,
}

/// The issuer and public keys passes are checked against.
#[derive(Clone, Debug)]
pub struct Passes {
    pub issuer: String,
    pub keys: HashMap<String, [u8; 32]>,
}

/// The service that knows the accounts and the machines.
#[derive(Clone, Debug)]
pub struct Service {
    pub address: String,
    pub secret_file: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSettings {
    listen: String,
    state_dir: PathBuf,
    install_dir: PathBuf,
    workspace: String,
    passes: RawPasses,
    #[serde(default)]
    service: Option<RawService>,
    #[serde(default)]
    ai_user: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPasses {
    issuer: String,
    keys: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawService {
    address: String,
    secret_file: PathBuf,
}

/// Reads and checks the settings file at `path`. The file's contents are never put in an
/// error's words.
pub fn read(path: &Path) -> anyhow::Result<Settings> {
    let text = std::fs::read_to_string(path).context("the settings file could not be read")?;
    let raw: RawSettings = serde_json::from_str(&text).context("the settings file is not right")?;
    let listen: SocketAddr = raw
        .listen
        .parse()
        .with_context(|| "the field `listen` is not a valid address")?;
    if raw.state_dir.as_os_str().is_empty() {
        bail!("the field `state_dir` is empty");
    }
    if raw.install_dir.as_os_str().is_empty() {
        bail!("the field `install_dir` is empty");
    }
    if !is_workspace(&raw.workspace) {
        bail!("the field `workspace` must be w_ followed by 20 letters or digits");
    }
    if raw.passes.issuer.is_empty() {
        bail!("the field `passes.issuer` is empty");
    }
    if raw.passes.keys.is_empty() {
        bail!("the field `passes.keys` has no keys");
    }
    let mut keys = HashMap::new();
    for (kid, shown) in &raw.passes.keys {
        let key: [u8; 32] = URL_SAFE_NO_PAD
            .decode(shown)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .with_context(|| {
                format!("the field `passes.keys.{kid}` is not 32 bytes in base64url")
            })?;
        keys.insert(kid.clone(), key);
    }
    let service = match raw.service {
        None => None,
        Some(service) => {
            if !blank_account::allowed(&service.address) {
                bail!("the field `service.address` is not a valid address");
            }
            File::open(&service.secret_file)
                .with_context(|| "the field `service.secret_file` is not readable")?;
            Some(Service {
                address: service.address,
                secret_file: service.secret_file,
            })
        }
    };
    Ok(Settings {
        listen,
        state_dir: raw.state_dir,
        install_dir: raw.install_dir,
        workspace: raw.workspace,
        passes: Passes {
            issuer: raw.passes.issuer,
            keys,
        },
        service,
        ai_user: raw.ai_user,
    })
}

fn is_workspace(id: &str) -> bool {
    id.strip_prefix("w_").is_some_and(|rest| {
        rest.len() == 20
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    })
}

/// What a running machine checks passes with.
pub(crate) struct Machine {
    issuer: String,
    workspace: String,
    keys: HashMap<String, [u8; 32]>,
    backups: Mutex<Option<Arc<crate::backup::Backups>>>,
}

impl Machine {
    pub(crate) fn new(passes: Passes, workspace: String) -> Machine {
        Machine {
            issuer: passes.issuer,
            workspace,
            keys: passes.keys,
            backups: Mutex::new(None),
        }
    }

    /// Keeps the copy job this machine runs.
    pub(crate) fn set_backups(&self, backups: Arc<crate::backup::Backups>) {
        *self.backups.lock().unwrap() = Some(backups);
    }

    /// The copy job this machine runs.
    pub(crate) fn backups(&self) -> Option<Arc<crate::backup::Backups>> {
        self.backups.lock().unwrap().clone()
    }

    pub(crate) fn check(&self, shown: &str, now: i64) -> Option<Claims> {
        pass::check(shown, &self.keys, &self.issuer, &self.workspace, now)
    }
}

/// Whether the server is quiet enough for a machine to be updated.
pub(crate) async fn is_quiet(shared: &Shared) -> bool {
    if crate::files_web::files_busy() {
        return false;
    }
    if shared.backups().is_some_and(|backups| backups.is_making()) {
        return false;
    }
    let Some(db) = shared.database() else {
        return false;
    };
    match db.has_active_turn().await {
        Ok(active) => !active,
        Err(_) => false,
    }
}

/// Answers `/up` with how far opening the workspace stands, and nothing more.
async fn up(State(shared): State<Arc<Shared>>) -> Response {
    let mut body = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "protocol": PROTOCOL_VERSION,
        "workspace": shared.up_phase(),
    });
    if shared.on_machine() {
        body["quiet"] = json!(is_quiet(&shared).await);
    }
    (
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

/// Serves the public door and, on loopback, the AI's tools, until the machine is told to stop.
pub(crate) async fn serve(
    shared: Arc<Shared>,
    nudged: mpsc::UnboundedReceiver<Nudge>,
    listen: SocketAddr,
    service: Option<Service>,
    state_dir: PathBuf,
    install_dir: PathBuf,
    workspace: String,
) -> anyhow::Result<()> {
    let folder = Some(std::path::absolute(&state_dir).unwrap_or_else(|_| state_dir.clone()));
    if let Some(service) = &service {
        crate::whatsapp::start(&shared, service.clone(), &state_dir, listen);
    }
    let backups = crate::backup::Backups::start(
        shared.clone(),
        service,
        state_dir.clone(),
        workspace.clone(),
    )?;
    shared.set_backups(backups.clone());
    if shared.take_backup_after_move() {
        let waiting = shared.clone();
        tokio::spawn(async move {
            let mut watch = waiting.workspace_watch();
            loop {
                if waiting.database().is_some() {
                    break;
                }
                if waiting.up_phase() == "failed" || watch.changed().await.is_err() {
                    return;
                }
            }
            match crate::backup::copy_now(&waiting).await {
                Ok(()) => tracing::info!("the copy after a move in was sent"),
                Err(why) => {
                    tracing::warn!(reason = %why, "the copy after a move in could not be sent")
                }
            }
        });
    }
    let moving = Arc::new(crate::moving_in::Moving::new(
        shared.clone(),
        state_dir,
        install_dir,
    ));
    let public = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("listen on {listen}"))?;
    let public = crate::limits::Limited::new(public);
    let tools = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .context("listen on this computer")?;
    let tools_port = tools.local_addr()?.port();
    let open = Router::new()
        .route("/up", get(up))
        .route(WS_PATH, any(ws::upgrade))
        .route("/export", get(crate::export::answer))
        .merge(crate::moving_in::routes(moving))
        .merge(crate::files_web::routes(folder.clone()))
        .with_state(shared.clone());
    let tools_router = Router::new()
        .route(mcp::PATH, post(mcp::answer))
        .with_state(shared.clone());
    tracing::info!(?listen, tools_port, "the Blank server is listening");
    tokio::spawn(watch_the_day(shared.clone()));
    let tools_url = format!("http://{}:{tools_port}{}", Ipv4Addr::LOCALHOST, mcp::PATH);
    shared.set_tools_url(tools_url.clone());
    tokio::spawn(turns::work(shared.clone(), nudged, tools_url, folder));
    let public = axum::serve(public, open).into_future();
    let tools = axum::serve(tools, tools_router).into_future();
    let served = tokio::select! {
        served = public => served.context("serve the public door"),
        served = tools => served.context("serve the AI's tools"),
        _ = shared.move_done() => {
            tracing::info!("the machine is restarting with the business that moved in");
            Ok(())
        }
        _ = boot::stopped() => {
            tracing::info!("the machine was told to stop");
            Ok(())
        }
    };
    backups.shutdown().await;
    served
}
