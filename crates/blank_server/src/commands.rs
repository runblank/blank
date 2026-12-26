//! The commands a person runs beside a machine: `copy` and `restore`.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;

use anyhow::{Context, bail};

use crate::machine;

/// Asks the running server for a copy and waits until it is in the store.
pub(crate) fn copy(settings_path: &Path) -> anyhow::Result<()> {
    let settings = machine::read(settings_path)?;
    if settings.service.is_none() {
        bail!("there is no copy store on this machine");
    }
    let socket = settings.state_dir.join(crate::backup::COPY_SOCKET);
    let mut stream = std::os::unix::net::UnixStream::connect(&socket)
        .with_context(|| "the Blank server is not running")?;
    stream
        .write_all(b"copy\n")
        .context("ask the Blank server for a copy")?;
    stream.flush().context("ask the Blank server for a copy")?;
    let mut line = String::new();
    let read = BufReader::new(stream)
        .read_line(&mut line)
        .context("read the answer from the Blank server")?;
    if read == 0 {
        bail!("the Blank server closed the connection without an answer");
    }
    let answer: serde_json::Value =
        serde_json::from_str(line.trim()).context("read the answer from the Blank server")?;
    if answer.get("ok").and_then(serde_json::Value::as_bool) == Some(true) {
        Ok(())
    } else {
        let why = answer
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("the copy could not be made");
        bail!("{why}");
    }
}
