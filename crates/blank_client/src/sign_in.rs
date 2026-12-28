//! Signing in to Blank through the browser: the catcher and the browser opener.

use std::{
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::Context;
use blank_protocol::SignInService;

/// Blank's own sign-in service: the Clerk app that Blank's accounts are kept in.
pub fn blank_sign_in() -> SignInService {
    SignInService {
        issuer: "https://clerk.runblank.com".to_string(),
        client: "mOavwrqAWRYFIg6h".to_string(),
    }
}

/// Opens `address` in the person's own browser. Accepts only `https://` addresses, or
/// `http://127.0.0.1` for a stand-in on this computer.
pub fn open_in_browser(address: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        may_open(address),
        "The sign-in address is not one Blank opens."
    );
    let program = opener();
    let mut command = std::process::Command::new(program);
    command
        .arg(address)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    hide_console(&mut command);
    let mut child = command
        .spawn()
        .with_context(|| format!("start {program} to open the browser"))?;
    std::thread::spawn(move || {
        child.wait().ok();
    });
    Ok(())
}

/// Whether an address may be handed to the browser: `https://`, or `http://127.0.0.1` for a
/// stand-in on this computer.
fn may_open(address: &str) -> bool {
    if address.starts_with("https://") {
        return true;
    }
    address
        .strip_prefix("http://127.0.0.1")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':') || rest.starts_with('/'))
}

/// The system program that opens an address in the person's browser.
fn opener() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    }
}

/// Starts `command` without any console window showing on Windows.
#[cfg(target_os = "windows")]
fn hide_console(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Starts `command` normally on systems without a console window flag.
#[cfg(not(target_os = "windows"))]
fn hide_console(_command: &mut std::process::Command) {}

/// How long a catcher waits for the browser before it gives up by itself.
const WAIT_LIMIT: Duration = Duration::from_secs(10 * 60);

/// How often the catcher looks again whether the wait should end.
const WAIT_STEP: Duration = Duration::from_millis(10);

/// How long reading one request from the browser may take.
const READ_WAIT: Duration = Duration::from_secs(2);

/// The most of a request from the browser the catcher reads.
const MOST_REQUEST: usize = 16 * 1024;

/// The top of the browser's sign-in pages: the page head, the styles and Blank's lowercase
/// lockup with its fills taken from the page's colours. Everything is inline so the page
/// works with the internet off.
const PAGE_TOP: &str = concat!(
    r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Blank</title>
<style>
:root {
  color-scheme: light dark;
  --ground: #FFFFFF;
  --ink: #141A18;
  --pencil: #106BA5;
}
@media (prefers-color-scheme: dark) {
  :root {
    --ground: #090C0B;
    --ink: #EEF1F0;
    --pencil: #8DD0E7;
  }
}
html, body {
  height: 100%;
  margin: 0;
}
body {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2rem;
  padding: 2rem;
  box-sizing: border-box;
  background: var(--ground);
  color: var(--ink);
  font-family: system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
  font-size: 18px;
  line-height: 1.5;
  text-align: center;
}
svg {
  display: block;
  height: 30px;
  width: auto;
}
p {
  margin: 0;
  max-width: 36rem;
}
</style>
</head>
<body>
"#,
    include_str!("../assets/blank-lockup-lowercase.svg"),
    r#"
<p>"#
);

/// The bottom of the browser's sign-in pages, after the sentence.
const PAGE_BOTTOM: &str = r#"</p>
</body>
</html>
"#;

/// What the browser shows when signing in worked.
const SUCCESS_WORDS: &str = "You are signed in. You can close this tab and go back to Blank.";

/// What the browser shows when signing in did not finish.
const FAILED_WORDS: &str = "Signing in did not finish. Go back to Blank and try again.";

/// One whole browser sign-in page: Blank's lockup above `sentence`.
fn page(sentence: &str) -> String {
    format!("{PAGE_TOP}{sentence}{PAGE_BOTTOM}")
}

/// The code and state the browser came back with. It has no `Debug`, so that they are never
/// printed by accident.
pub struct Callback {
    /// The code the sign-in service gave the browser.
    pub code: String,
    /// The state that matches this attempt.
    pub state: String,
}

/// A listener on this computer only that waits for the browser to come back after a person
/// signs in.
pub struct Catcher {
    listener: TcpListener,
    address: String,
    stop: Arc<AtomicBool>,
    path: &'static str,
    success: &'static str,
    failure: &'static str,
}

/// Ends a catcher's wait early from another thread. Cheap to clone.
#[derive(Clone)]
pub struct GiveUp(Arc<AtomicBool>);

impl GiveUp {
    /// Ends the catcher's wait early. Does nothing when it has already ended.
    pub fn give_up(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl Catcher {
    /// Starts listening on `127.0.0.1`, on a port the system picks.
    pub fn start() -> anyhow::Result<Catcher> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).context("listen for the sign-in")?;
        let port = listener
            .local_addr()
            .context("find the sign-in listener's port")?
            .port();
        listener
            .set_nonblocking(true)
            .context("watch for the sign-in")?;
        let address = format!("http://127.0.0.1:{port}/callback");
        tracing::info!(port, "the sign-in catcher listens");
        Ok(Catcher {
            listener,
            address,
            stop: Arc::new(AtomicBool::new(false)),
            path: "/callback",
            success: SUCCESS_WORDS,
            failure: FAILED_WORDS,
        })
    }

    /// Starts listening on `127.0.0.1`, on a port the system picks, for a sign-in that comes
    /// back to `http://localhost:<port>` and whose page says `words`.
    pub fn start_localhost(words: &'static str) -> anyhow::Result<Catcher> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).context("listen for the sign-in")?;
        let port = listener
            .local_addr()
            .context("find the sign-in listener's port")?
            .port();
        listener
            .set_nonblocking(true)
            .context("watch for the sign-in")?;
        let address = format!("http://localhost:{port}");
        tracing::info!(port, "the localhost catcher listens");
        Ok(Catcher {
            listener,
            address,
            stop: Arc::new(AtomicBool::new(false)),
            path: "/",
            success: words,
            failure: words,
        })
    }

    /// The address the browser comes back to: `http://127.0.0.1:<port>/callback`, or
    /// `http://localhost:<port>` when started for a localhost sign-in.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Gives a way to end the wait early from another thread.
    pub fn give_up(&self) -> GiveUp {
        GiveUp(self.stop.clone())
    }

    /// Waits for the browser to come back once. Returns the code and state it brought, or
    /// `None` when signing in did not finish, was given up, or took longer than ten minutes.
    pub fn wait(self) -> Option<Callback> {
        let deadline = Instant::now() + WAIT_LIMIT;
        loop {
            if self.stop.load(Ordering::SeqCst) || Instant::now() >= deadline {
                return None;
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    if let Some(result) = answer(&mut stream, self.path, self.success, self.failure)
                    {
                        return result;
                    }
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(WAIT_STEP);
                }
                Err(_) => std::thread::sleep(WAIT_STEP),
            }
        }
    }
}

/// A listener on this computer only for the AI's own sign-in page to send the browser
/// back to its port.
pub struct PageCatcher {
    listener: TcpListener,
    stop: Arc<AtomicBool>,
}

/// One browser request the AI's sign-in page sent back, waiting for the answer to show.
pub struct CameBack {
    target: String,
    stream: TcpStream,
}

impl PageCatcher {
    /// Starts listening on `127.0.0.1` at `port`, the port the AI's sign-in page comes
    /// back to. Fails when another program holds that port.
    pub fn start(port: u16) -> anyhow::Result<PageCatcher> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .with_context(|| format!("listen on port {port} for the AI's sign-in"))?;
        listener
            .set_nonblocking(true)
            .context("watch for the AI's sign-in")?;
        tracing::info!(port, "the AI sign-in catcher listens");
        Ok(PageCatcher {
            listener,
            stop: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Gives a way to end the wait early from another thread.
    pub fn give_up(&self) -> GiveUp {
        GiveUp(self.stop.clone())
    }

    /// Waits for the browser to come back once with a path and query. Returns the request
    /// to hand the server, or `None` when it was given up or took longer than ten minutes.
    pub fn wait(self) -> Option<CameBack> {
        let deadline = Instant::now() + WAIT_LIMIT;
        loop {
            if self.stop.load(Ordering::SeqCst) || Instant::now() >= deadline {
                return None;
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_write_timeout(Some(READ_WAIT));
                    let Some((method, target)) = read_request(&mut stream) else {
                        respond(&mut stream, "400 Bad Request", "text/plain", "Bad request.");
                        continue;
                    };
                    if method != "GET" {
                        respond(&mut stream, "400 Bad Request", "text/plain", "Bad request.");
                        continue;
                    }
                    if !target.contains('?') {
                        respond(&mut stream, "404 Not Found", "text/plain", "Not found.");
                        continue;
                    }
                    return Some(CameBack { target, stream });
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(WAIT_STEP);
                }
                Err(_) => std::thread::sleep(WAIT_STEP),
            }
        }
    }
}

impl CameBack {
    /// The path and query the browser came back with.
    pub fn target(&self) -> &str {
        &self.target
    }

    /// Answers the browser with the good page when the server accepted it, or the other
    /// one when it did not.
    pub fn answer(mut self, accepted: bool) {
        let words = if accepted {
            SUCCESS_WORDS
        } else {
            FAILED_WORDS
        };
        respond(&mut self.stream, "200 OK", "text/html", &page(words));
    }
}

/// Answers one request from the browser. `None` keeps waiting; `Some` ends the wait.
fn answer(
    stream: &mut TcpStream,
    expected: &str,
    success: &str,
    failure: &str,
) -> Option<Option<Callback>> {
    let Some((method, target)) = read_request(stream) else {
        respond(stream, "400 Bad Request", "text/plain", "Bad request.");
        return None;
    };
    if method != "GET" {
        respond(stream, "400 Bad Request", "text/plain", "Bad request.");
        return None;
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    if path != expected {
        respond(stream, "404 Not Found", "text/plain", "Not found.");
        return None;
    }
    if let (Some(code), Some(state)) = (query_value(query, "code"), query_value(query, "state")) {
        respond(stream, "200 OK", "text/html", &page(success));
        return Some(Some(Callback { code, state }));
    }
    if query_value(query, "error").is_some() {
        respond(stream, "200 OK", "text/html", &page(failure));
        return Some(None);
    }
    respond(stream, "400 Bad Request", "text/plain", "Bad request.");
    None
}

/// Reads one request from the browser and gives its method and target.
fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(READ_WAIT)).ok()?;
    let mut seen = Vec::new();
    let mut chunk = [0; 1024];
    while seen.len() < MOST_REQUEST {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            break;
        }
        seen.extend_from_slice(&chunk[..read]);
        if seen.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&seen);
    let mut parts = text.lines().next()?.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    Some((method, target))
}

/// The percent-decoded value of one query parameter. `None` when it is not there.
fn query_value(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (percent_decode(key) == name).then(|| percent_decode(value))
    })
}

/// Percent-decodes one part of a query string.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
            if let Some(byte) = hex {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Sends one whole answer to the browser and closes the connection.
fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &str) {
    let answer = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(answer.as_bytes());
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catcher_gives_back_a_code_and_state() {
        let catcher = Catcher::start().unwrap();
        let port = catcher.listener.local_addr().unwrap().port();
        let waiting = std::thread::spawn(move || catcher.wait());
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /callback?code=a%2Fb&state=xyz HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.contains("You are signed in. You can close this tab and go back to Blank."));
        let callback = waiting.join().unwrap().unwrap();
        assert_eq!(callback.code, "a/b");
        assert_eq!(callback.state, "xyz");
    }

    #[test]
    fn a_request_to_another_path_does_not_end_the_wait() {
        let catcher = Catcher::start().unwrap();
        let port = catcher.listener.local_addr().unwrap().port();
        let waiting = std::thread::spawn(move || catcher.wait());
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /other HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.contains("Not found."));
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiting.is_finished());

        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /callback?code=c&state=s HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let callback = waiting.join().unwrap().unwrap();
        assert_eq!(callback.code, "c");
        assert_eq!(callback.state, "s");
    }

    #[test]
    fn giving_up_ends_the_wait_and_frees_the_port() {
        let catcher = Catcher::start().unwrap();
        let port = catcher.listener.local_addr().unwrap().port();
        let give_up = catcher.give_up();
        let waiting = std::thread::spawn(move || catcher.wait());
        give_up.give_up();
        assert!(waiting.join().unwrap().is_none());
        TcpListener::bind(("127.0.0.1", port)).unwrap();
    }

    #[test]
    fn the_localhost_catcher_answers_at_the_root_with_its_words() {
        let catcher = Catcher::start_localhost("You can go back to Blank.").unwrap();
        let address = catcher.address().to_string();
        assert!(address.starts_with("http://localhost:"));
        let port: u16 = address
            .rsplit_once(':')
            .and_then(|(_, port)| port.parse().ok())
            .unwrap();
        let waiting = std::thread::spawn(move || catcher.wait());
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /?code=a%2Fb&state=xyz HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.contains("You can go back to Blank."));
        let callback = waiting.join().unwrap().unwrap();
        assert_eq!(callback.code, "a/b");
        assert_eq!(callback.state, "xyz");
    }
}
