//! What the server and the app that starts it say to each other before the app connects.

use std::io::{BufRead, Read, Write};

use anyhow::Context;
use blank_core::APP_ID;
use blank_db::DbConfig;
use blank_protocol::{Boot, PROTOCOL_VERSION, Ready};
use tokio::sync::oneshot;

/// Reads the one line the app writes first.
pub(crate) fn read() -> anyhow::Result<Boot> {
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .context("read the line the app writes first")?;
    serde_json::from_str(line.trim()).context("understand the line the app writes first")
}

/// Where the workspace's database lives: the normal places, unless the app named others.
pub(crate) fn db_config(boot: &Boot) -> anyhow::Result<DbConfig> {
    let mut config = DbConfig::for_app(APP_ID)?;
    if let Some(state_dir) = &boot.state_dir {
        config.state_dir = state_dir.clone();
    }
    if let Some(install_dir) = &boot.install_dir {
        config.install_dir = install_dir.clone();
    }
    config.preview = boot.preview.is_some();
    if config.preview && boot.state_dir.is_none() {
        anyhow::bail!("A preview workspace needs a folder of its own.");
    }
    Ok(config)
}

/// Tells the app that the server listens on `port`: one line on standard output.
pub(crate) fn say_ready(port: u16) -> anyhow::Result<()> {
    let ready = Ready {
        protocol: PROTOCOL_VERSION,
        port,
    };
    let mut line = serde_json::to_string(&ready).context("write the ready line")?;
    line.push('\n');
    let mut out = std::io::stdout().lock();
    out.write_all(line.as_bytes())
        .context("write the ready line")?;
    out.flush().context("write the ready line")
}

/// Watches standard input for its end. That is how the app says it is leaving, and what
/// the operating system does for an app that died. Whatever arrives before the end is not
/// read as anything.
pub(crate) fn watch_for_the_end() -> anyhow::Result<oneshot::Receiver<()>> {
    let (ended, end) = oneshot::channel();
    std::thread::Builder::new()
        .name("blank-server-stdin".to_string())
        .spawn(move || {
            let mut stdin = std::io::stdin().lock();
            let mut buffer = [0u8; 256];
            loop {
                match stdin.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let _ = ended.send(());
        })
        .context("start the thread that watches for the app leaving")?;
    Ok(end)
}

/// Ends when the system asks the server to stop, with SIGTERM or SIGINT.
#[cfg(unix)]
pub(crate) async fn stopped() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut term), Ok(mut int)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) else {
        std::future::pending::<()>().await;
        return;
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv() => {}
    }
}

/// Ends when the system asks the server to stop.
#[cfg(not(unix))]
pub(crate) async fn stopped() {
    let _ = tokio::signal::ctrl_c().await;
}
