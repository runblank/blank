use crate::Database;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use rand::RngExt;
use rand::distr::Alphanumeric;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::{AssertSqlSafe, ConnectOptions, PgConnection, PgPool, Row};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The copy format this Blank writes and reads.
pub const COPY_FORMAT: u32 = 1;
/// The most bytes a manifest may take in a copy file.
const MOST_MANIFEST_BYTES: u64 = 1024 * 1024;

/// What a copy keeps of people's own conversations and mail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyKind {
    /// Everything, for backups and for moving a business.
    Full,
    /// The owner's download: the owner's own conversation and mail, and nobody else's.
    OwnerDownload,
}

/// What a copy says about the workspace it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyManifest {
    /// The format of the copy file.
    pub format: u32,
    /// The Blank version that made the copy.
    pub made_by: String,
    /// When the copy was made, in UTC.
    pub made_at: String,
    /// The time zone the workspace used when the copy was made.
    pub time_zone: String,
    /// The PostgreSQL release the database was dumped from.
    pub postgres: String,
    /// How many rows each table of the workspace has.
    pub tables: BTreeMap<String, i64>,
    /// How many files the workspace has and how many bytes they take.
    pub files: CopyFiles,
    /// How many bytes of the copy file come before its first file under `files/`.
    #[serde(skip)]
    pub files_from: u64,
}

/// The number and total size of the files in a copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyFiles {
    /// How many files there are.
    pub count: u64,
    /// How many bytes they take together.
    pub bytes: u64,
}

/// How a copy or a bring-back is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyProgress {
    /// The lists and rules: the roles, the database and its records.
    Records,
    /// The workspace's files, this many done of this many.
    Files { done: u64, total: u64 },
    /// Checking that a brought-back workspace matches its copy.
    Checking,
}

/// A way to ask a copy or a bring-back to stop.
#[derive(Clone, Default)]
pub struct CopyStop(Arc<AtomicBool>);

impl CopyStop {
    /// A fresh stop that has not been told to stop.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks the copy or bring-back to stop.
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether it was asked to stop.
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// What went wrong with a copy, a manifest or a bring-back.
#[derive(Debug)]
pub enum CopyError {
    /// The copy is in a newer format than this Blank reads.
    NewerFormat { found: u32, supported: u32 },
    /// The copy was made by a newer Blank with SQL this one does not have.
    NewerBlank { made_by: String, this: &'static str },
    /// The file is damaged, cut short, or not a copy file.
    BadCopy(String),
    /// A file went away or changed its length while the copy was being made.
    FileChanged,
    /// An entry of the copy is not safe to name a file with.
    UnsafeEntry(String),
    /// The copy holds more than the caller allows.
    TooLarge { limit: u64 },
    /// The caller asked to stop.
    Stopped,
    /// The workspace folder already holds something.
    NotEmpty(PathBuf),
    /// What came back does not match the copy.
    Mismatch(String),
    /// A program or the database failed.
    Failed(String),
}

impl fmt::Display for CopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NewerFormat { found, supported } => write!(
                f,
                "this copy is in format {found}, newer than the format {supported} this Blank reads"
            ),
            Self::NewerBlank { made_by, this } => write!(
                f,
                "this copy was made by Blank {made_by}, newer than this Blank {this} with SQL it does not have"
            ),
            Self::BadCopy(why) => write!(f, "this copy is not whole: {why}"),
            Self::FileChanged => write!(f, "a file changed while the copy was made"),
            Self::UnsafeEntry(name) => write!(f, "this copy entry is refused: {name}"),
            Self::TooLarge { limit } => {
                write!(
                    f,
                    "this copy unpacks to more than the allowed {limit} bytes"
                )
            }
            Self::Stopped => write!(f, "the copy was stopped"),
            Self::NotEmpty(path) => {
                write!(f, "the workspace folder {} is not empty", path.display())
            }
            Self::Mismatch(why) => write!(f, "what came back does not match the copy: {why}"),
            Self::Failed(why) => write!(f, "the copy failed: {why}"),
        }
    }
}

impl std::error::Error for CopyError {}

/// The tables that hold one person's own conversations and mail, and the condition that
/// keeps only the owner's rows, in the order their foreign keys need.
const OWNED_TABLES: [(&str, &str); 11] = [
    ("blank_core.threads", "t.person = 'admin'"),
    (
        "blank_core.turns",
        "EXISTS (SELECT 1 FROM blank_core.threads th WHERE th.id = t.thread_id AND th.person = 'admin')",
    ),
    ("blank_core.mail_accounts", "t.person = 'admin'"),
    ("blank_core.mail_threads", "t.person = 'admin'"),
    ("blank_core.mail_messages", "t.person = 'admin'"),
    (
        "blank_core.mail_attachments",
        "EXISTS (SELECT 1 FROM blank_core.mail_messages m WHERE m.id = t.message_id AND m.person = 'admin')",
    ),
    ("blank_core.mail_readings", "t.person = 'admin'"),
    ("blank_core.mail_reading_fingerprints", "t.person = 'admin'"),
    ("blank_core.mail_ai_addresses", "t.person = 'admin'"),
    (
        "blank_core.mail_suggestions",
        "EXISTS (SELECT 1 FROM blank_core.mail_suggestion_people mp WHERE mp.suggestion_id = t.id AND mp.person = 'admin')",
    ),
    (
        "blank_core.mail_suggestion_people",
        "EXISTS (SELECT 1 FROM blank_core.mail_suggestion_people mine WHERE mine.suggestion_id = t.suggestion_id AND mine.person = 'admin')",
    ),
];

/// One entry that belongs in a copy file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CopyEntry {
    Manifest,
    Roles,
    Dump,
    OwnerRows(String),
    File(String),
    FilesJson,
}

/// Judges the name of an entry of a copy file and gives what it holds.
pub(crate) fn parse_entry_name(name: &str) -> Result<CopyEntry, CopyError> {
    if name.starts_with('/') || name.split('/').any(|part| part == "..") {
        return Err(CopyError::UnsafeEntry(name.to_string()));
    }
    match name {
        "manifest.json" => Ok(CopyEntry::Manifest),
        "roles.sql" => Ok(CopyEntry::Roles),
        "workspace.dump" => Ok(CopyEntry::Dump),
        "files.json" => Ok(CopyEntry::FilesJson),
        _ => {
            if let Some(table) = name.strip_prefix("owner/") {
                return if OWNED_TABLES
                    .iter()
                    .any(|(known, _)| known.strip_prefix("blank_core.") == Some(table))
                {
                    Ok(CopyEntry::OwnerRows(table.to_string()))
                } else {
                    Err(CopyError::BadCopy(format!(
                        "the owner's rows are not for the table {table}"
                    )))
                };
            }
            match name.strip_prefix("files/") {
                Some(path)
                    if !path.is_empty()
                        && !path.ends_with('/')
                        && path.split('/').all(|part| !part.is_empty() && part != ".") =>
                {
                    Ok(CopyEntry::File(path.to_string()))
                }
                _ => Err(CopyError::BadCopy(format!(
                    "the entry {name} does not belong in a copy"
                ))),
            }
        }
    }
}

fn owner_columns(line: &str) -> Result<Vec<String>, CopyError> {
    let columns: Vec<String> = serde_json::from_str(line)
        .map_err(|_| bad("the owner's rows have unreadable column names"))?;
    let unique: HashSet<&str> = columns.iter().map(String::as_str).collect();
    if columns.is_empty()
        || columns.iter().any(|column| column.is_empty())
        || unique.len() != columns.len()
    {
        return Err(bad("the owner's rows have bad column names"));
    }
    Ok(columns)
}

/// Checks the first line of a copy's owner rows: a JSON list of column names.
fn check_owner_file(path: &Path) -> Result<(), CopyError> {
    let file = File::open(path)
        .map_err(|error| CopyError::Failed(format!("open the owner's rows: {error}")))?;
    let mut line = String::new();
    BufReader::new(file)
        .read_line(&mut line)
        .map_err(|error| CopyError::Failed(format!("read the owner's rows: {error}")))?;
    if !line.ends_with('\n') {
        return Err(bad("the owner's rows have no column names"));
    }
    owner_columns(&line)?;
    Ok(())
}

/// Reads what a copy says about itself without unpacking it.
pub fn read_copy_manifest(path: &Path) -> Result<CopyManifest, CopyError> {
    let file = File::open(path)
        .map_err(|error| CopyError::BadCopy(format!("cannot open the copy: {error}")))?;
    let mut archive = tar::Archive::new(GzDecoder::new(file));
    let mut entries = archive
        .entries()
        .map_err(|error| CopyError::BadCopy(format!("cannot read the copy: {error}")))?;
    let first = entries
        .next()
        .ok_or_else(|| CopyError::BadCopy("it has no entries".to_string()))?
        .map_err(|error| CopyError::BadCopy(format!("cannot read the first entry: {error}")))?;
    if !first.header().entry_type().is_file() {
        return Err(CopyError::BadCopy(
            "the manifest is not a regular file".to_string(),
        ));
    }
    let name = first
        .path()
        .map_err(|error| CopyError::BadCopy(format!("cannot read the first name: {error}")))?;
    let name = name
        .to_str()
        .ok_or_else(|| CopyError::UnsafeEntry("a name that is not UTF-8".to_string()))?;
    if parse_entry_name(name)? != CopyEntry::Manifest {
        return Err(CopyError::BadCopy(
            "it does not begin with manifest.json".to_string(),
        ));
    }
    if first.size() > MOST_MANIFEST_BYTES {
        return Err(CopyError::BadCopy("the manifest is too large".to_string()));
    }
    let mut bytes = Vec::with_capacity(first.size() as usize);
    first
        .take(MOST_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| CopyError::BadCopy(format!("cannot read the manifest: {error}")))?;
    if bytes.len() as u64 > MOST_MANIFEST_BYTES {
        return Err(CopyError::BadCopy("the manifest is too large".to_string()));
    }
    let manifest: CopyManifest = serde_json::from_slice(&bytes)
        .map_err(|error| CopyError::BadCopy(format!("the manifest is not readable: {error}")))?;
    check_manifest(&manifest)?;
    Ok(manifest)
}

/// Refuses a manifest of a newer format or a newer Blank.
pub(crate) fn check_manifest(manifest: &CopyManifest) -> Result<(), CopyError> {
    if manifest.format > COPY_FORMAT {
        return Err(CopyError::NewerFormat {
            found: manifest.format,
            supported: COPY_FORMAT,
        });
    }
    if manifest.format != COPY_FORMAT {
        return Err(CopyError::BadCopy(format!(
            "format {} is not a copy format",
            manifest.format
        )));
    }
    let this = env!("CARGO_PKG_VERSION");
    match compare_versions(&manifest.made_by, this) {
        Some(std::cmp::Ordering::Greater) => Err(CopyError::NewerBlank {
            made_by: manifest.made_by.clone(),
            this,
        }),
        Some(_) => Ok(()),
        None => Err(CopyError::BadCopy(format!(
            "the maker version {} is not a version",
            manifest.made_by
        ))),
    }
}

fn compare_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    fn parts(text: &str) -> Option<([u64; 3], Option<Vec<&str>>)> {
        let core = text.split('+').next()?;
        let (nums, pre) = match core.split_once('-') {
            Some((nums, pre)) => (nums, Some(pre.split('.').collect())),
            None => (core, None),
        };
        let mut out = [0; 3];
        let mut found = nums.split('.');
        for slot in &mut out {
            *slot = found.next()?.parse().ok()?;
        }
        if found.next().is_some() {
            return None;
        }
        Some((out, pre))
    }
    let (na, pre_a) = parts(a)?;
    let (nb, pre_b) = parts(b)?;
    if na != nb {
        return Some(na.cmp(&nb));
    }
    match (pre_a, pre_b) {
        (None, None) => Some(std::cmp::Ordering::Equal),
        (None, Some(_)) => Some(std::cmp::Ordering::Greater),
        (Some(_), None) => Some(std::cmp::Ordering::Less),
        (Some(pa), Some(pb)) => {
            for (x, y) in pa.iter().zip(pb.iter()) {
                let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                    (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if order != std::cmp::Ordering::Equal {
                    return Some(order);
                }
            }
            Some(pa.len().cmp(&pb.len()))
        }
    }
}

type TarWriter = tar::Builder<GzEncoder<File>>;

fn check_stop(stop: &CopyStop) -> Result<(), CopyError> {
    if stop.is_stopped() {
        Err(CopyError::Stopped)
    } else {
        Ok(())
    }
}

fn temp_beside(path: &Path, tag: &str) -> Result<PathBuf, CopyError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| CopyError::Failed("the file needs a name".to_string()))?;
    let suffix: String = rand::rng()
        .sample_iter(&Alphanumeric)
        .take(12)
        .map(char::from)
        .collect();
    Ok(parent.join(format!(".{name}.{tag}-{suffix}")))
}

fn create_private(path: &Path) -> Result<File, CopyError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .map_err(|error| CopyError::Failed(format!("create a temporary file: {error}")))
}

fn create_private_dir(path: &Path) -> Result<(), CopyError> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(path)
        .map_err(|error| CopyError::Failed(format!("create a temporary folder: {error}")))
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn append_bytes(writer: &mut TarWriter, name: &str, data: &[u8]) -> Result<(), CopyError> {
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_mtime(0);
    header.set_entry_type(tar::EntryType::Regular);
    writer
        .append_data(&mut header, name, data)
        .map_err(|error| CopyError::Failed(format!("write {name} into the copy: {error}")))
}

fn finish_copy(mut writer: TarWriter, temp: &Path, dest: &Path) -> Result<(), CopyError> {
    writer
        .finish()
        .map_err(|error| CopyError::Failed(format!("finish the copy archive: {error}")))?;
    let file = writer
        .into_inner()
        .map_err(|error| CopyError::Failed(format!("finish the copy archive: {error}")))?
        .finish()
        .map_err(|error| CopyError::Failed(format!("finish the compressed copy: {error}")))?;
    file.sync_all()
        .map_err(|error| CopyError::Failed(format!("flush the copy: {error}")))?;
    fs::rename(temp, dest)
        .map_err(|error| CopyError::Failed(format!("put the copy in its place: {error}")))?;
    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty())
        && let Ok(dir) = File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn flush_copy(writer: &mut TarWriter) -> Result<u64, CopyError> {
    writer
        .get_mut()
        .flush()
        .map_err(|error| CopyError::Failed(format!("flush the copy: {error}")))?;
    writer
        .get_mut()
        .get_mut()
        .stream_position()
        .map_err(|error| CopyError::Failed(format!("measure the copy: {error}")))
}

async fn role_pool(
    port: u16,
    database: &str,
    role: &str,
    password: &str,
) -> Result<PgPool, CopyError> {
    let options = PgConnectOptions::new_without_pgpass()
        .host("127.0.0.1")
        .port(port)
        .username(role)
        .password(password)
        .database(database)
        .ssl_mode(PgSslMode::Disable)
        .options([("search_path", "pg_catalog")])
        .disable_statement_logging();
    PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|error| CopyError::Failed(format!("connect to the {database} database: {error}")))
}

async fn admin_pool(port: u16, database: &str, password: &str) -> Result<PgPool, CopyError> {
    role_pool(port, database, crate::SUPERUSER, password).await
}

fn owned_filter(schema: &str, table: &str) -> Option<&'static str> {
    if schema != "blank_core" {
        return None;
    }
    OWNED_TABLES
        .iter()
        .find(|(name, _)| name.strip_prefix("blank_core.") == Some(table))
        .map(|(_, filter)| *filter)
}

async fn table_counts(
    conn: &mut PgConnection,
    kind: CopyKind,
) -> Result<BTreeMap<String, i64>, CopyError> {
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT n.nspname, c.relname FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname IN ('org', 'blank_core', 'whatsapp') AND c.relkind IN ('r', 'p') \
         ORDER BY n.nspname, c.relname",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| CopyError::Failed(format!("list the workspace's tables: {error}")))?;
    let mut counts = BTreeMap::new();
    for (schema, table) in tables {
        let sql = if kind == CopyKind::OwnerDownload
            && let Some(filter) = owned_filter(&schema, &table)
        {
            format!("SELECT count(*) FROM blank_core.{table} t WHERE {filter}")
        } else {
            format!(
                "SELECT count(*) FROM {}.{}",
                quote_name(&schema),
                quote_name(&table)
            )
        };
        let count: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut *conn)
            .await
            .map_err(|error| {
                CopyError::Failed(format!("count the rows of {schema}.{table}: {error}"))
            })?;
        counts.insert(format!("{schema}.{table}"), count);
    }
    Ok(counts)
}

async fn owned_columns(
    conn: &mut PgConnection,
) -> Result<Vec<(&'static str, &'static str, Vec<String>)>, CopyError> {
    let mut out = Vec::with_capacity(OWNED_TABLES.len());
    for &(table, filter) in &OWNED_TABLES {
        let columns = table_columns(&mut *conn, table).await?;
        out.push((table, filter, columns));
    }
    Ok(out)
}

fn copy_text_value(text: &str, out: &mut Vec<u8>) {
    for &byte in text.as_bytes() {
        match byte {
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\x08' => out.extend_from_slice(b"\\b"),
            b'\x0c' => out.extend_from_slice(b"\\f"),
            b'\x0b' => out.extend_from_slice(b"\\v"),
            _ => out.push(byte),
        }
    }
}

async fn append_owner_table(
    conn: &mut PgConnection,
    writer: &mut TarWriter,
    target: &Path,
    table: &str,
    filter: &str,
    columns: &[String],
    stop: &CopyStop,
) -> Result<(), CopyError> {
    check_stop(stop)?;
    let name = table.strip_prefix("blank_core.").unwrap_or(table);
    let temp = temp_beside(target, "owner")?;
    let _cleanup = RemoveOnDrop(temp.clone());
    let mut file = create_private(&temp)?;
    let header = serde_json::to_vec(columns)
        .map_err(|error| CopyError::Failed(format!("write the owner's columns: {error}")))?;
    file.write_all(&header)
        .and_then(|()| file.write_all(b"\n"))
        .map_err(|error| CopyError::Failed(format!("write the owner's rows: {error}")))?;
    let select = columns
        .iter()
        .map(|column| format!("t.{}::text", quote_name(column)))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("SELECT {select} FROM {table} t WHERE {filter}");
    let rows = sqlx::query(AssertSqlSafe(sql))
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| CopyError::Failed(format!("read the owner's rows of {table}: {error}")))?;
    let mut line = Vec::new();
    for row in rows {
        check_stop(stop)?;
        line.clear();
        for index in 0..columns.len() {
            if index > 0 {
                line.push(b'\t');
            }
            let value: Option<String> = row
                .try_get(index)
                .map_err(|error| CopyError::Failed(format!("read the owner's rows: {error}")))?;
            match value {
                Some(text) => copy_text_value(&text, &mut line),
                None => line.extend_from_slice(b"\\N"),
            }
        }
        line.push(b'\n');
        file.write_all(&line)
            .map_err(|error| CopyError::Failed(format!("write the owner's rows: {error}")))?;
    }
    drop(file);
    let size = fs::metadata(&temp)
        .map_err(|error| CopyError::Failed(format!("measure the owner's rows: {error}")))?
        .len();
    append_file(writer, &format!("owner/{name}"), &temp, size)
}

fn quote_name(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

async fn manifest_of(
    db: &Database,
    conn: &mut PgConnection,
    tables: BTreeMap<String, i64>,
    files: CopyFiles,
) -> Result<CopyManifest, CopyError> {
    let (made_at, postgres): (String, String) = sqlx::query_as(
        "SELECT to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         current_setting('server_version')",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| CopyError::Failed(format!("read the time and version: {error}")))?;
    Ok(CopyManifest {
        format: COPY_FORMAT,
        made_by: env!("CARGO_PKG_VERSION").to_string(),
        made_at,
        time_zone: db.time_zone().to_string(),
        postgres,
        tables,
        files,
        files_from: 0,
    })
}

struct WorkspacePlace {
    state_dir: PathBuf,
    bin_dir: PathBuf,
    port: u16,
    password: String,
}

impl Clone for WorkspacePlace {
    fn clone(&self) -> Self {
        Self {
            state_dir: self.state_dir.clone(),
            bin_dir: self.bin_dir.clone(),
            port: self.port,
            password: self.password.clone(),
        }
    }
}

struct ExactReader<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Read for ExactReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        let most = buf.len().min(self.left as usize);
        let read = self.inner.read(&mut buf[..most])?;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "a file ended before its size",
            ));
        }
        self.left -= read as u64;
        Ok(read)
    }
}

fn append_file(
    writer: &mut TarWriter,
    name: &str,
    path: &Path,
    size: u64,
) -> Result<(), CopyError> {
    let file =
        File::open(path).map_err(|error| CopyError::Failed(format!("open {name}: {error}")))?;
    let mut header = tar::Header::new_gnu();
    header.set_size(size);
    header.set_mode(0o644);
    header.set_mtime(0);
    header.set_entry_type(tar::EntryType::Regular);
    writer
        .append_data(
            &mut header,
            name,
            ExactReader {
                inner: file,
                left: size,
            },
        )
        .map_err(|error| CopyError::Failed(format!("write {name} into the copy: {error}")))
}

fn run_program(
    mut command: Command,
    stop: Option<&CopyStop>,
    what: &str,
) -> Result<std::process::Output, CopyError> {
    use std::time::Duration;
    let mut child = command
        .spawn()
        .map_err(|error| CopyError::Failed(format!("{what}: {error}")))?;
    let out_reader = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    });
    let err_reader = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    });
    let status = loop {
        if stop.is_some_and(CopyStop::is_stopped) {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(reader) = out_reader {
                let _ = reader.join();
            }
            if let Some(reader) = err_reader {
                let _ = reader.join();
            }
            return Err(CopyError::Stopped);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CopyError::Failed(format!("{what}: {error}")));
            }
        }
    };
    let stdout = out_reader
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();
    let stderr = err_reader
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

fn run_pg_dump(
    place: &WorkspacePlace,
    snapshot: &str,
    out: &Path,
    kind: CopyKind,
    stop: &CopyStop,
) -> Result<(), CopyError> {
    let file = create_private(out)?;
    let mut args = pg_args(place.port, &["-d", "blank", "-Fc"]);
    args.push(format!("--snapshot={snapshot}").into());
    if kind == CopyKind::OwnerDownload {
        for (table, _) in OWNED_TABLES {
            args.push(format!("--exclude-table-data={table}").into());
        }
    }
    let mut command = pg_command(place.bin_dir.join("pg_dump"), args, &place.password);
    command.stdout(Stdio::from(file)).stderr(Stdio::piped());
    let output = run_program(command, Some(stop), "run pg_dump")?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(CopyError::Failed(format!("pg_dump failed: {why}")));
    }
    Ok(())
}

struct HashingReader<R> {
    inner: R,
    hasher: Sha256,
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.hasher.update(&buf[..read]);
        Ok(read)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyFileList {
    pub files: Vec<CopyFileEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyFileEntry {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

struct PlannedFile {
    rel: String,
    path: PathBuf,
    bytes: u64,
}

fn file_changed(error: io::Error) -> CopyError {
    if error.kind() == io::ErrorKind::NotFound {
        CopyError::FileChanged
    } else {
        CopyError::Failed(format!("look at the workspace's files: {error}"))
    }
}

fn scan_files(root: &Path) -> Result<Vec<PlannedFile>, CopyError> {
    let mut out = Vec::new();
    if !root.exists() {
        return Ok(out);
    }
    walk_files(root, "", &mut out)?;
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

fn walk_files(dir: &Path, prefix: &str, out: &mut Vec<PlannedFile>) -> Result<(), CopyError> {
    let mut entries = match fs::read_dir(dir) {
        Ok(entries) => entries
            .collect::<Result<Vec<_>, _>>()
            .map_err(file_changed)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(CopyError::FileChanged);
        }
        Err(error) => {
            return Err(CopyError::Failed(format!(
                "read the workspace's files: {error}"
            )));
        }
    };
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().into_string().map_err(|_| {
            CopyError::Failed(format!("a file name in {} is not UTF-8", dir.display()))
        })?;
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(CopyError::FileChanged);
            }
            Err(error) => {
                return Err(CopyError::Failed(format!(
                    "look at the workspace's files: {error}"
                )));
            }
        };
        if kind.is_dir() {
            walk_files(&entry.path(), &rel, out)?;
        } else if kind.is_file() {
            let bytes = match entry.metadata() {
                Ok(meta) => meta.len(),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(CopyError::FileChanged);
                }
                Err(error) => {
                    return Err(CopyError::Failed(format!(
                        "look at the workspace's files: {error}"
                    )));
                }
            };
            out.push(PlannedFile {
                rel,
                path: entry.path(),
                bytes,
            });
        } else {
            return Err(CopyError::Failed(format!(
                "files/{rel} is not a regular file"
            )));
        }
    }
    Ok(())
}

fn append_hashed_file(
    writer: &mut TarWriter,
    name: &str,
    path: &Path,
    size: u64,
) -> Result<String, CopyError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(CopyError::FileChanged);
        }
        Err(error) => return Err(CopyError::Failed(format!("open {name}: {error}"))),
    };
    if file
        .metadata()
        .map_err(|error| CopyError::Failed(format!("look at {name}: {error}")))?
        .len()
        != size
    {
        return Err(CopyError::FileChanged);
    }
    let mut reader = HashingReader {
        inner: ExactReader {
            inner: file,
            left: size,
        },
        hasher: Sha256::new(),
    };
    let mut header = tar::Header::new_gnu();
    header.set_size(size);
    header.set_mode(0o644);
    header.set_mtime(0);
    header.set_entry_type(tar::EntryType::Regular);
    if let Err(error) = writer.append_data(&mut header, name, &mut reader) {
        return if error.kind() == io::ErrorKind::UnexpectedEof {
            Err(CopyError::FileChanged)
        } else {
            Err(CopyError::Failed(format!(
                "write {name} into the copy: {error}"
            )))
        };
    }
    let after = fs::metadata(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            CopyError::FileChanged
        } else {
            CopyError::Failed(format!("look at {name}: {error}"))
        }
    })?;
    if after.len() != size {
        return Err(CopyError::FileChanged);
    }
    Ok(hex(&reader.hasher.finalize()))
}

impl Database {
    fn place(&self) -> Result<WorkspacePlace, CopyError> {
        let settings = {
            let guard = self
                .inner
                .postgresql
                .lock()
                .map_err(|_| CopyError::Failed("the database handle is closed".to_string()))?;
            let postgres = guard
                .as_ref()
                .ok_or_else(|| CopyError::Failed("the database is not running".to_string()))?;
            postgres.settings().clone()
        };
        let state_dir = settings
            .data_dir
            .parent()
            .ok_or_else(|| CopyError::Failed("the workspace folder is unknown".to_string()))?
            .to_path_buf();
        let password = fs::read_to_string(state_dir.join("superuser.pwd"))
            .map_err(|error| CopyError::Failed(format!("read the database password: {error}")))?
            .trim()
            .to_string();
        Ok(WorkspacePlace {
            state_dir,
            bin_dir: settings.installation_dir.join("bin"),
            port: settings.port,
            password,
        })
    }
}

fn pg_command(program: PathBuf, args: Vec<OsString>, password: &str) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .env("PGPASSWORD", password)
        .env("PGCLIENTENCODING", "UTF8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in [
        "PGHOST",
        "PGPORT",
        "PGUSER",
        "PGDATABASE",
        "PGPASSFILE",
        "PGOPTIONS",
    ] {
        command.env_remove(name);
    }
    command
}

fn pg_args_for(role: &str, port: u16, extra: &[&str]) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-h",
        "127.0.0.1",
        "-p",
        &port.to_string(),
        "-U",
        role,
        "--no-password",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    args.extend(extra.iter().map(OsString::from));
    args
}

fn pg_args(port: u16, extra: &[&str]) -> Vec<OsString> {
    pg_args_for("postgres", port, extra)
}

fn capture(
    program: PathBuf,
    args: Vec<OsString>,
    password: &str,
    what: &str,
    stop: &CopyStop,
) -> Result<Vec<u8>, CopyError> {
    let output = run_program(pg_command(program, args, password), Some(stop), what)?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(CopyError::Failed(format!("{what} failed: {why}")));
    }
    Ok(output.stdout)
}

fn dump_roles(place: &WorkspacePlace, stop: &CopyStop) -> Result<Vec<u8>, CopyError> {
    let raw = capture(
        place.bin_dir.join("pg_dumpall"),
        pg_args(place.port, &["--roles-only", "--no-role-passwords"]),
        &place.password,
        "read the workspace's roles",
        stop,
    )?;
    let mut out = Vec::with_capacity(raw.len());
    for line in raw.split_inclusive(|&byte| byte == b'\n') {
        let mut body = line;
        while let Some((last, rest)) = body.split_last() {
            if *last == b'\n' || *last == b'\r' {
                body = rest;
            } else {
                break;
            }
        }
        if body != b"CREATE ROLE postgres;" {
            out.extend_from_slice(line);
        }
    }
    Ok(out)
}

fn split_guc_list(text: &str) -> Result<Vec<String>, CopyError> {
    let mut items = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while matches!(chars.peek(), Some(ch) if ch.is_whitespace() || *ch == ',') {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let mut item = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            loop {
                match chars.next() {
                    None => return Err(bad("a setting's list has an open quote")),
                    Some('"') if chars.peek() == Some(&'"') => {
                        chars.next();
                        item.push('"');
                    }
                    Some('"') => break,
                    Some(ch) => item.push(ch),
                }
            }
            while matches!(chars.peek(), Some(ch) if ch.is_whitespace()) {
                chars.next();
            }
            if chars.peek().is_some_and(|ch| *ch != ',') {
                return Err(bad("a setting's list has a value after a quote"));
            }
        } else {
            while let Some(&ch) = chars.peek() {
                if ch == ',' {
                    break;
                }
                chars.next();
                if ch == '\\' {
                    if let Some(escaped) = chars.next() {
                        item.push(escaped);
                    }
                } else {
                    item.push(ch);
                }
            }
            while item.ends_with(char::is_whitespace) {
                item.pop();
            }
        }
        items.push(item);
    }
    if items.is_empty() {
        items.push(String::new());
    }
    Ok(items)
}

async fn database_role_settings(
    conn: &mut PgConnection,
) -> Result<Vec<(String, Vec<String>)>, CopyError> {
    sqlx::query_as(
        "SELECT r.rolname, s.setconfig FROM pg_catalog.pg_db_role_setting s \
         JOIN pg_catalog.pg_roles r ON r.oid = s.setrole \
         WHERE s.setdatabase = (SELECT oid FROM pg_catalog.pg_database WHERE datname = 'blank') \
           AND r.rolname NOT IN ('blank_core', 'org', 'postgres') \
         ORDER BY r.rolname",
    )
    .fetch_all(conn)
    .await
    .map_err(|error| CopyError::Failed(format!("read the roles' settings: {error}")))
}

fn append_role_settings(
    roles: &mut Vec<u8>,
    settings: &[(String, Vec<String>)],
) -> Result<(), CopyError> {
    for (role, config) in settings {
        for entry in config {
            let Some((name, value)) = entry.split_once('=') else {
                return Err(CopyError::Failed(format!(
                    "a setting on {role} cannot be read"
                )));
            };
            let values = if name.eq_ignore_ascii_case("search_path") {
                split_guc_list(value)?
                    .iter()
                    .map(|item| crate::quote_literal(item))
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                crate::quote_literal(value)
            };
            roles.extend_from_slice(
                format!(
                    "ALTER ROLE {} IN DATABASE blank SET {} TO {};\n",
                    crate::quote_identifier(role),
                    crate::quote_identifier(name),
                    values
                )
                .as_bytes(),
            );
        }
    }
    Ok(())
}

impl Database {
    /// Writes a copy of this open workspace to `path`.
    pub fn make_copy(
        &self,
        path: &Path,
        kind: CopyKind,
        stop: &CopyStop,
        mut progress: impl FnMut(CopyProgress),
    ) -> Result<CopyManifest, CopyError> {
        check_stop(stop)?;
        progress(CopyProgress::Records);
        let place = self.place()?;
        let owner_kind = kind == CopyKind::OwnerDownload;
        let temp = temp_beside(path, "copy")?;
        let _cleanup = RemoveOnDrop(temp.clone());
        let dump = temp_beside(path, "dump")?;
        let _dump_cleanup = RemoveOnDrop(dump.clone());
        let file = create_private(&temp)?;
        let mut writer = tar::Builder::new(GzEncoder::new(file, Compression::default()));
        let (mut manifest, planned, files_from) = self.block_on(async {
            let admin = admin_pool(place.port, "blank", &place.password).await?;
            let _guard = self.inner.org_writes.lock().await;
            let mut tx = admin
                .begin_with("BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
                .await
                .map_err(|error| CopyError::Failed(format!("begin a snapshot: {error}")))?;
            let snapshot: String = sqlx::query_scalar("SELECT pg_export_snapshot()")
                .fetch_one(&mut *tx)
                .await
                .map_err(|error| CopyError::Failed(format!("take a snapshot: {error}")))?;
            // Only the files folder is copied: private state beside it, such as mail
            // secrets under mail/, is never in any copy.
            let planned = scan_files(&place.state_dir.join("files"))?;
            let file_bytes = planned
                .iter()
                .try_fold(0u64, |total, file| total.checked_add(file.bytes))
                .ok_or_else(|| {
                    CopyError::Failed("the files are too many bytes to count".to_string())
                })?;
            let totals = CopyFiles {
                count: planned.len() as u64,
                bytes: file_bytes,
            };
            let roles_place = place.clone();
            let roles_stop = stop.clone();
            let mut roles =
                tokio::task::spawn_blocking(move || dump_roles(&roles_place, &roles_stop))
                    .await
                    .map_err(|error| CopyError::Failed(format!("read the roles: {error}")))??;
            let settings = database_role_settings(&mut tx).await?;
            append_role_settings(&mut roles, &settings)?;
            drop(_guard);
            let owned = if owner_kind {
                Some(owned_columns(&mut tx).await?)
            } else {
                None
            };
            let tables = table_counts(&mut tx, kind).await?;
            let manifest = manifest_of(self, &mut tx, tables, totals).await?;
            let bytes = serde_json::to_vec(&manifest)
                .map_err(|error| CopyError::Failed(format!("write the manifest: {error}")))?;
            append_bytes(&mut writer, "manifest.json", &bytes)?;
            append_bytes(&mut writer, "roles.sql", &roles)?;
            let dump_place = place.clone();
            let dump_snapshot = snapshot.clone();
            let dump_path = dump.clone();
            let dump_stop = stop.clone();
            tokio::task::spawn_blocking(move || {
                run_pg_dump(&dump_place, &dump_snapshot, &dump_path, kind, &dump_stop)
            })
            .await
            .map_err(|error| CopyError::Failed(format!("dump the database: {error}")))??;
            let size = fs::metadata(&dump)
                .map_err(|error| CopyError::Failed(format!("measure the database dump: {error}")))?
                .len();
            append_file(&mut writer, "workspace.dump", &dump, size)?;
            if let Some(tables) = owned {
                for (table, filter, columns) in tables {
                    append_owner_table(&mut tx, &mut writer, path, table, filter, &columns, stop)
                        .await?;
                }
            }
            let files_from = if planned.is_empty() {
                None
            } else {
                Some(flush_copy(&mut writer)?)
            };
            Ok::<_, CopyError>((manifest, planned, files_from))
        })?;
        let total = planned.len() as u64;
        progress(CopyProgress::Files { done: 0, total });
        let mut records = Vec::with_capacity(planned.len());
        for (index, file) in planned.into_iter().enumerate() {
            check_stop(stop)?;
            let name = format!("files/{}", file.rel);
            let sha256 = append_hashed_file(&mut writer, &name, &file.path, file.bytes)?;
            records.push(CopyFileEntry {
                path: file.rel,
                bytes: file.bytes,
                sha256,
            });
            progress(CopyProgress::Files {
                done: index as u64 + 1,
                total,
            });
        }
        check_stop(stop)?;
        let list = CopyFileList { files: records };
        let bytes = serde_json::to_vec(&list)
            .map_err(|error| CopyError::Failed(format!("write files.json: {error}")))?;
        append_bytes(&mut writer, "files.json", &bytes)?;
        finish_copy(writer, &temp, path)?;
        manifest.files_from = match files_from {
            Some(at) => at,
            None => fs::metadata(path)
                .map_err(|error| CopyError::Failed(format!("measure the copy: {error}")))?
                .len(),
        };
        Ok(manifest)
    }
}

fn bad(why: impl Into<String>) -> CopyError {
    CopyError::BadCopy(why.into())
}

/// Unpacks a copy into a new folder that will become a workspace.
pub fn unpack_copy(
    copy_path: &Path,
    folder: &Path,
    max_bytes: u64,
    stop: &CopyStop,
    mut progress: impl FnMut(CopyProgress),
) -> Result<CopyManifest, CopyError> {
    let manifest = read_copy_manifest(copy_path)?;
    check_stop(stop)?;
    create_private_dir(folder)?;
    let result = (|| {
        let file = File::open(copy_path).map_err(|error| bad(format!("open the copy: {error}")))?;
        let mut archive = tar::Archive::new(GzDecoder::new(file));
        let meta = folder.join(".copy");
        create_private_dir(&meta)?;
        create_private_dir(&folder.join("files"))?;
        let total = manifest.files.count;
        progress(CopyProgress::Files { done: 0, total });
        let mut phase = 0u8;
        let mut used = 0u64;
        let mut done = 0u64;
        let mut extracted = BTreeMap::new();
        let mut owner_seen = BTreeSet::new();
        let mut listed: Option<CopyFileList> = None;
        {
            let mut entries = archive
                .entries()
                .map_err(|error| bad(format!("read the copy: {error}")))?;
            for item in &mut entries {
                check_stop(stop)?;
                let mut entry =
                    item.map_err(|error| bad(format!("a copy entry is cut or damaged: {error}")))?;
                if !entry.header().entry_type().is_file() {
                    return Err(CopyError::UnsafeEntry(
                        "a link, folder or device in a copy".into(),
                    ));
                }
                let size = entry.size();
                used = used
                    .checked_add(size)
                    .filter(|used| *used <= max_bytes)
                    .ok_or(CopyError::TooLarge { limit: max_bytes })?;
                let path = entry
                    .path()
                    .map_err(|error| bad(format!("a copy entry has no name: {error}")))?;
                let name = path
                    .to_str()
                    .ok_or_else(|| CopyError::UnsafeEntry("a name that is not UTF-8".into()))?;
                match parse_entry_name(name)? {
                    CopyEntry::Manifest => {
                        if phase != 0 || size > MOST_MANIFEST_BYTES {
                            return Err(bad("the manifest is out of place"));
                        }
                        io::copy(&mut entry, &mut io::sink())
                            .map_err(|error| bad(format!("the manifest is cut: {error}")))?;
                        phase = 1;
                    }
                    CopyEntry::Roles => {
                        if phase != 1 {
                            return Err(bad("roles.sql is out of place"));
                        }
                        save_entry(&mut entry, &meta.join("roles.sql"), "roles.sql")?;
                        phase = 2;
                    }
                    CopyEntry::Dump => {
                        if phase != 2 {
                            return Err(bad("workspace.dump is out of place"));
                        }
                        save_entry(&mut entry, &meta.join("workspace.dump"), "workspace.dump")?;
                        phase = 3;
                    }
                    CopyEntry::OwnerRows(table) => {
                        if !(3..=4).contains(&phase) {
                            return Err(bad("the owner's rows are out of place"));
                        }
                        if !owner_seen.insert(table.clone()) {
                            return Err(bad(format!("owner/{table} appears too often")));
                        }
                        let dest = meta.join(format!("owner-{table}"));
                        save_entry(&mut entry, &dest, "the owner's rows")?;
                        check_owner_file(&dest)?;
                        phase = 4;
                    }
                    CopyEntry::File(rel) => {
                        if !(3..=5).contains(&phase) {
                            return Err(bad(format!("files/{rel} is out of place")));
                        }
                        if done >= manifest.files.count {
                            return Err(bad(format!("files/{rel} appears too often")));
                        }
                        phase = 5;
                        let dest = folder.join("files").join(&rel);
                        if let Some(parent) = dest.parent() {
                            fs::create_dir_all(parent).map_err(|error| {
                                CopyError::Failed(format!(
                                    "make the folder for files/{rel}: {error}"
                                ))
                            })?;
                        }
                        let mut out = create_private(&dest)
                            .map_err(|_| CopyError::Failed(format!("create files/{rel}")))?;
                        let mut reader = HashingReader {
                            inner: &mut entry,
                            hasher: Sha256::new(),
                        };
                        let copied = io::copy(&mut reader, &mut out)
                            .map_err(|error| bad(format!("files/{rel} is cut: {error}")))?;
                        if copied != size {
                            return Err(CopyError::Mismatch(format!(
                                "files/{rel} has the wrong size"
                            )));
                        }
                        extracted.insert(rel, (size, hex(&reader.hasher.finalize())));
                        done += 1;
                        progress(CopyProgress::Files { done, total });
                    }
                    CopyEntry::FilesJson => {
                        if !(3..=5).contains(&phase) {
                            return Err(bad("files.json is out of place"));
                        }
                        save_entry(&mut entry, &meta.join("files.json"), "files.json")?;
                        listed = Some(read_file_list(&meta.join("files.json"))?);
                        phase = 6;
                    }
                }
            }
        }
        if phase != 6 {
            return Err(bad("the copy ends before files.json"));
        }
        check_files(
            &manifest,
            listed.unwrap_or(CopyFileList { files: Vec::new() }),
            &extracted,
        )?;
        let mut decoder = archive.into_inner();
        let mut tail = Vec::new();
        decoder
            .read_to_end(&mut tail)
            .map_err(|error| bad(format!("the copy is cut or damaged: {error}")))?;
        if let Some(at) = tail.iter().position(|byte| *byte != 0) {
            return Err(bad(format!("the copy has extra bytes at {at}")));
        }
        Ok::<_, CopyError>(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(folder);
    }
    result.map(|()| manifest)
}

fn read_file_list(path: &Path) -> Result<CopyFileList, CopyError> {
    let bytes =
        fs::read(path).map_err(|error| CopyError::Failed(format!("read files.json: {error}")))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| bad(format!("files.json is not readable: {error}")))
}

fn check_files(
    manifest: &CopyManifest,
    list: CopyFileList,
    extracted: &BTreeMap<String, (u64, String)>,
) -> Result<(), CopyError> {
    if list.files.len() as u64 != manifest.files.count {
        return Err(CopyError::Mismatch(format!(
            "the manifest says {} files and files.json lists {}",
            manifest.files.count,
            list.files.len()
        )));
    }
    let mut listed = HashSet::new();
    let mut bytes = 0u64;
    for item in &list.files {
        match parse_entry_name(&format!("files/{}", item.path)) {
            Ok(CopyEntry::File(path)) if path == item.path => {}
            _ => return Err(CopyError::UnsafeEntry(format!("files/{}", item.path))),
        }
        if !listed.insert(item.path.as_str()) {
            return Err(CopyError::Mismatch(format!(
                "files.json lists {} twice",
                item.path
            )));
        }
        bytes = bytes
            .checked_add(item.bytes)
            .ok_or_else(|| CopyError::Mismatch("the file sizes are too large".to_string()))?;
        let Some((size, sha)) = extracted.get(&item.path) else {
            return Err(CopyError::Mismatch(format!(
                "file {} is missing",
                item.path
            )));
        };
        if size != &item.bytes || sha != &item.sha256 {
            return Err(CopyError::Mismatch(format!(
                "file {} does not match its size and hash",
                item.path
            )));
        }
    }
    if let Some(extra) = extracted
        .keys()
        .find(|path| !listed.contains(path.as_str()))
    {
        return Err(CopyError::Mismatch(format!("file {extra} is extra")));
    }
    if bytes != manifest.files.bytes {
        return Err(CopyError::Mismatch(format!(
            "the manifest says {} file bytes, files.json says {bytes}",
            manifest.files.bytes
        )));
    }
    Ok(())
}

fn save_entry<R: Read>(data: &mut R, dest: &Path, what: &str) -> Result<u64, CopyError> {
    let mut out = create_private(dest).map_err(|_| CopyError::Failed(format!("create {what}")))?;
    io::copy(data, &mut out).map_err(|error| bad(format!("{what} is cut or damaged: {error}")))
}

fn pg_bin_dir(install_dir: &Path) -> Result<PathBuf, CopyError> {
    let version = crate::POSTGRESQL_VERSION.trim_start_matches('=');
    let mut dirs = vec![
        install_dir.join("bin"),
        install_dir.join(version).join("bin"),
    ];
    if let Ok(entries) = fs::read_dir(install_dir) {
        dirs.extend(entries.flatten().map(|entry| entry.path().join("bin")));
    }
    dirs.into_iter()
        .find(|dir| dir.join("initdb").is_file() || dir.join("initdb.exe").is_file())
        .ok_or_else(|| {
            CopyError::Failed(format!(
                "find PostgreSQL programs in {}",
                install_dir.display()
            ))
        })
}

fn why(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).trim().to_string()
}

/// A temporary PostgreSQL server for one restore, stopped when dropped.
struct RestoreServer {
    bin: PathBuf,
    data: PathBuf,
    running: bool,
}

impl RestoreServer {
    /// Initializes and starts a database in `folder` from the programs in `install_dir`.
    /// The superuser password is read from `folder/superuser.pwd`.
    fn start(install_dir: &Path, folder: &Path, stop: &CopyStop) -> Result<(Self, u16), CopyError> {
        let bin = pg_bin_dir(install_dir)?;
        let data = folder.join("data");
        let mut init = Command::new(bin.join("initdb"));
        init.arg("-D")
            .arg(&data)
            .args(["-U", "postgres", "--auth=password", "--pwfile"])
            .arg(folder.join("superuser.pwd"))
            .args(["-E", "UTF8"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let init = run_program(init, Some(stop), "run initdb")?;
        if !init.status.success() {
            return Err(CopyError::Failed(format!("initdb failed: {}", why(&init))));
        }
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0")
                .map_err(|error| CopyError::Failed(format!("find a port: {error}")))?;
            listener
                .local_addr()
                .map_err(|error| CopyError::Failed(format!("read the port: {error}")))?
                .port()
        };
        let log = folder.join(".copy").join("postgres.log");
        let options =
            format!("-F -p {port} -c listen_addresses=127.0.0.1 -c unix_socket_directories=");
        let mut started = Command::new(bin.join("pg_ctl"));
        started
            .arg("-D")
            .arg(&data)
            .arg("-l")
            .arg(&log)
            .args(["-w", "-t", "60", "-o"])
            .arg(&options)
            .arg("start")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let started = match run_program(started, Some(stop), "run pg_ctl") {
            Ok(output) => output,
            Err(error) => {
                let _ = Command::new(bin.join("pg_ctl"))
                    .arg("-D")
                    .arg(&data)
                    .args(["-m", "immediate", "-w", "stop"])
                    .output();
                return Err(error);
            }
        };
        if !started.status.success() {
            let log = fs::read_to_string(&log).unwrap_or_default();
            let _ = Command::new(bin.join("pg_ctl"))
                .arg("-D")
                .arg(&data)
                .args(["-m", "immediate", "-w", "stop"])
                .output();
            return Err(CopyError::Failed(format!(
                "start the temporary database: {}",
                log.trim()
            )));
        }
        Ok((
            Self {
                bin,
                data,
                running: true,
            },
            port,
        ))
    }

    fn stop_now(&self) -> Result<(), CopyError> {
        let mut stop = Command::new(self.bin.join("pg_ctl"));
        stop.arg("-D")
            .arg(&self.data)
            .args(["-m", "fast", "-w", "stop"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let out = run_program(stop, None, "run pg_ctl")?;
        if !out.status.success() {
            return Err(CopyError::Failed(format!(
                "stop the temporary database: {}",
                why(&out)
            )));
        }
        Ok(())
    }

    fn stop(mut self) -> Result<(), CopyError> {
        let result = self.stop_now();
        self.running = false;
        result
    }
}

impl Drop for RestoreServer {
    fn drop(&mut self) {
        if self.running {
            let _ = self.stop_now();
        }
    }
}

fn write_private(path: &Path, bytes: &[u8], what: &str) -> Result<(), CopyError> {
    let mut file = create_private(path).map_err(|_| CopyError::Failed(format!("create {what}")))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| CopyError::Failed(format!("write {what}: {error}")))
}

fn acl_list(archive: &[u8]) -> Result<String, CopyError> {
    let text = std::str::from_utf8(archive).map_err(|_| role_bad())?;
    let mut out = String::new();
    for line in text.lines() {
        let Some((_, rest)) = line.split_once("; ") else {
            continue;
        };
        let mut parts = rest.splitn(3, ' ');
        let _catalog = parts.next();
        let _oid = parts.next();
        let Some(desc) = parts.next() else {
            continue;
        };
        if desc.starts_with("ACL ") || desc.starts_with("DEFAULT ACL ") {
            out.push_str(line);
            out.push('\n');
        }
    }
    Ok(out)
}

fn acl_script(sql: &[u8]) -> Result<String, CopyError> {
    let text = std::str::from_utf8(sql).map_err(|_| role_bad())?;
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("\\restrict ") || trimmed.starts_with("\\unrestrict ") {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("SET SESSION AUTHORIZATION ")
            && let Some(name) = rest.trim_end().strip_suffix(';')
        {
            out.push_str("SET ROLE ");
            out.push_str(name);
            out.push_str(";\n");
            continue;
        }
        if trimmed.trim_end() == "RESET SESSION AUTHORIZATION;" {
            out.push_str("RESET ROLE;\n");
            continue;
        }
        out.push_str(line);
    }
    Ok(out)
}

async fn table_columns(conn: &mut PgConnection, table: &str) -> Result<Vec<String>, CopyError> {
    sqlx::query_scalar(
        "SELECT a.attname::text \
           FROM pg_catalog.pg_attribute a \
          WHERE a.attrelid = $1::regclass AND a.attnum > 0 AND NOT a.attisdropped \
            AND a.attgenerated = '' \
          ORDER BY a.attnum",
    )
    .bind(table)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| CopyError::Failed(format!("read the columns of {table}: {error}")))
}

fn split_owner_rows(bytes: &[u8]) -> Result<(Vec<String>, &[u8]), CopyError> {
    let Some(at) = bytes.iter().position(|&byte| byte == b'\n') else {
        return Err(bad("the owner's rows have no column names"));
    };
    let line = std::str::from_utf8(&bytes[..at])
        .map_err(|_| bad("the owner's rows have unreadable column names"))?;
    Ok((owner_columns(line)?, &bytes[at + 1..]))
}

/// Puts the rows of the owner's own conversations and mail into their tables, all of them
/// or none, checking they name only real columns and belong only to the owner.
async fn restore_owner_rows(
    folder: &Path,
    port: u16,
    password: &str,
    stop: &CopyStop,
) -> Result<(), CopyError> {
    let present: Vec<(&str, PathBuf)> = OWNED_TABLES
        .iter()
        .filter_map(|(table, _)| {
            let name = table.strip_prefix("blank_core.").unwrap_or(table);
            let path = folder.join(format!("owner-{name}"));
            path.is_file().then_some((*table, path))
        })
        .collect();
    if present.is_empty() {
        return Ok(());
    }
    let pool = role_pool(port, "blank", "blank_restore", password).await?;
    let outcome: Result<(), CopyError> = async {
        let mut tx = pool
            .begin()
            .await
            .map_err(|error| CopyError::Failed(format!("begin the owner's rows: {error}")))?;
        for (table, path) in &present {
            check_stop(stop)?;
            let bytes = fs::read(path)
                .map_err(|error| CopyError::Failed(format!("read the owner's rows: {error}")))?;
            let (columns, rows) = split_owner_rows(&bytes)?;
            let actual = table_columns(&mut tx, table).await?;
            let mut allowed: HashSet<&str> = actual.iter().map(String::as_str).collect();
            if columns.len() != actual.len()
                || columns
                    .iter()
                    .any(|column| !allowed.remove(column.as_str()))
            {
                return Err(bad(format!(
                    "the owner's rows for {table} have unknown columns"
                )));
            }
            let name = table.strip_prefix("blank_core.").unwrap_or(table);
            let columns_sql = columns
                .iter()
                .map(|column| quote_name(column))
                .collect::<Vec<_>>()
                .join(", ");
            let statement = format!(
                "COPY {}.{} ({columns_sql}) FROM STDIN",
                quote_name("blank_core"),
                quote_name(name)
            );
            let mut copy = tx.copy_in_raw(&statement).await.map_err(|error| {
                CopyError::Failed(format!("begin copying the owner's rows: {error}"))
            })?;
            copy.send(rows)
                .await
                .map_err(|_| bad(format!("the owner's rows for {table} are not right")))?;
            copy.finish()
                .await
                .map_err(|_| bad(format!("the owner's rows for {table} are not right")))?;
        }
        for (table, filter) in &OWNED_TABLES {
            let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} t WHERE NOT ({filter}))");
            let foreign: bool = sqlx::query_scalar(AssertSqlSafe(sql))
                .fetch_one(&mut *tx)
                .await
                .map_err(|error| CopyError::Failed(format!("check the owner's rows: {error}")))?;
            if foreign {
                return Err(bad("the owner's rows include someone else's"));
            }
        }
        for table in [
            "blank_core.threads",
            "blank_core.turns",
            "blank_core.mail_threads",
            "blank_core.mail_messages",
            "blank_core.mail_attachments",
            "blank_core.mail_readings",
        ] {
            let sql = format!(
                "SELECT pg_catalog.setval(pg_catalog.pg_get_serial_sequence('{table}', 'id'), \
                 coalesce((SELECT max(id) FROM {table}), 0) + 1, false)"
            );
            sqlx::query(AssertSqlSafe(sql))
                .execute(&mut *tx)
                .await
                .map_err(|error| {
                    CopyError::Failed(format!("set the counter of {table}: {error}"))
                })?;
        }
        tx.commit()
            .await
            .map_err(|error| CopyError::Failed(format!("commit the owner's rows: {error}")))?;
        Ok(())
    }
    .await;
    pool.close().await;
    outcome
}

/// Brings the roles and database of an unpacked copy into a workspace folder.
fn restore_database(
    workspace: &Path,
    install_dir: &Path,
    manifest: &CopyManifest,
    stop: &CopyStop,
    copy_use: CopyUse,
    mut progress: impl FnMut(CopyProgress),
) -> Result<(), CopyError> {
    progress(CopyProgress::Records);
    check_stop(stop)?;
    let password = crate::random_password();
    let password_path = workspace.join("superuser.pwd");
    write_private(&password_path, password.as_bytes(), "superuser.pwd")?;
    let bin = pg_bin_dir(install_dir)?;
    let (server, port) = RestoreServer::start(install_dir, workspace, stop)?;
    let roles = fs::read(workspace.join(".copy").join("roles.sql"))
        .map_err(|error| CopyError::Failed(format!("read the copy's roles: {error}")))?;
    let script = read_role_script(&roles)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| CopyError::Failed(format!("start the check runtime: {error}")))?;
    let restore_password = runtime.block_on(apply_role_actions(port, &password, &script))?;
    let dump = workspace.join(".copy").join("workspace.dump");
    let mut args = pg_args_for(
        "blank_restore",
        port,
        &["-d", "blank", "--exit-on-error", "--no-acl"],
    );
    args.push(dump.clone().into_os_string());
    capture(
        bin.join("pg_restore"),
        args,
        &restore_password,
        "restore the database",
        stop,
    )?;
    let listed = capture(
        bin.join("pg_restore"),
        vec![OsString::from("-l"), dump.clone().into_os_string()],
        &restore_password,
        "list the rights",
        stop,
    )?;
    let list = acl_list(&listed)?;
    if !list.is_empty() {
        let list_path = workspace.join(".copy").join("acl.list");
        write_private(&list_path, list.as_bytes(), "acl.list")?;
        let sql = capture(
            bin.join("pg_restore"),
            vec![
                OsString::from("-L"),
                list_path.into_os_string(),
                OsString::from("-f"),
                OsString::from("-"),
                dump.into_os_string(),
            ],
            &restore_password,
            "write the rights",
            stop,
        )?;
        let sql = acl_script(&sql)?;
        runtime.block_on(async {
            let pool = role_pool(port, "blank", "blank_restore", &restore_password).await?;
            sqlx::raw_sql(AssertSqlSafe(sql))
                .execute(&pool)
                .await
                .map_err(|_| role_bad())?;
            pool.close().await;
            Ok::<_, CopyError>(())
        })?;
    }
    runtime.block_on(restore_owner_rows(
        &workspace.join(".copy"),
        port,
        &restore_password,
        stop,
    ))?;
    progress(CopyProgress::Checking);
    runtime.block_on(verify_restored(port, &restore_password, manifest, &script))?;
    if copy_use == CopyUse::Backup {
        runtime.block_on(actions_wait_again(port, &password))?;
    }
    runtime.block_on(async {
        let pool = admin_pool(port, "blank", &password).await?;
        sqlx::query("ALTER DATABASE blank OWNER TO blank_core")
            .execute(&pool)
            .await
            .map_err(|_| role_bad())?;
        sqlx::query("DROP OWNED BY blank_restore")
            .execute(&pool)
            .await
            .map_err(|_| role_bad())?;
        sqlx::query("DROP ROLE blank_restore")
            .execute(&pool)
            .await
            .map_err(|_| role_bad())?;
        pool.close().await;
        Ok::<_, CopyError>(())
    })?;
    check_stop(stop)?;
    server.stop()?;
    Ok(())
}

enum Tok {
    Word(String),
    Str(String),
    Num(String),
    Quoted(String),
    Punct(char),
}

impl Tok {
    fn keyword(&self, word: &str) -> bool {
        matches!(self, Self::Word(text) if text.eq_ignore_ascii_case(word))
    }

    fn ident(&self) -> Option<String> {
        match self {
            Self::Word(text) => Some(text.to_ascii_lowercase()),
            Self::Quoted(text) => Some(text.clone()),
            _ => None,
        }
    }
}

fn read_escape_string(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
) -> Result<String, CopyError> {
    let mut out = String::new();
    loop {
        match chars.next() {
            None => return Err(bad("a string never ends")),
            Some('\'') if chars.peek() == Some(&'\'') => {
                chars.next();
                out.push('\'');
            }
            Some('\'') => break,
            Some('\\') => {
                let Some(escaped) = chars.next() else {
                    return Err(bad("a string never ends"));
                };
                match escaped {
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'x' => {
                        let mut value = 0u32;
                        let mut count = 0;
                        while count < 2
                            && let Some(digit) = chars.peek().and_then(|ch| ch.to_digit(16))
                        {
                            chars.next();
                            value = value * 16 + digit;
                            count += 1;
                        }
                        if count == 0 {
                            return Err(bad("a string has a bad escape"));
                        }
                        out.push(
                            char::from_u32(value)
                                .ok_or_else(|| bad("a string has a bad escape"))?,
                        );
                    }
                    'u' | 'U' => {
                        let digits = if escaped == 'u' { 4 } else { 8 };
                        let mut value = 0u32;
                        for _ in 0..digits {
                            let digit = chars
                                .next()
                                .and_then(|ch| ch.to_digit(16))
                                .ok_or_else(|| bad("a string has a bad escape"))?;
                            value = value * 16 + digit;
                        }
                        out.push(
                            char::from_u32(value)
                                .ok_or_else(|| bad("a string has a bad escape"))?,
                        );
                    }
                    '0'..='7' => {
                        let mut value = escaped.to_digit(8).unwrap_or(0);
                        let mut count = 1;
                        while count < 3
                            && let Some(digit) = chars.peek().and_then(|ch| ch.to_digit(8))
                        {
                            chars.next();
                            value = value * 8 + digit;
                            count += 1;
                        }
                        out.push(
                            char::from_u32(value)
                                .ok_or_else(|| bad("a string has a bad escape"))?,
                        );
                    }
                    other => out.push(other),
                }
            }
            Some(ch) => out.push(ch),
        }
    }
    Ok(out)
}

fn sql_statements(sql: &str) -> Result<Vec<Vec<Tok>>, CopyError> {
    let mut out = Vec::new();
    let mut current = Vec::new();
    let mut chars = sql.chars().peekable();
    let mut restricted: Option<String> = None;
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
        } else if ch == '-' && chars.clone().nth(1) == Some('-') {
            while chars.next().is_some_and(|c| c != '\n') {}
        } else if ch == '/' && chars.clone().nth(1) == Some('*') {
            chars.next();
            chars.next();
            let mut depth = 1;
            while depth > 0 {
                match chars.next() {
                    Some('/') if chars.peek() == Some(&'*') => {
                        chars.next();
                        depth += 1;
                    }
                    Some('*') if chars.peek() == Some(&'/') => {
                        chars.next();
                        depth -= 1;
                    }
                    Some(_) => {}
                    None => return Err(bad("a comment never ends")),
                }
            }
        } else if ch == '\\' {
            if !current.is_empty() {
                return Err(bad("roles.sql has a backslash line inside a statement"));
            }
            chars.next();
            let mut line = String::new();
            while chars.peek().is_some_and(|c| *c != '\n') {
                line.extend(chars.next());
            }
            let mut parts = line.split_whitespace();
            let command = parts.next().unwrap_or("");
            let key = parts.next().unwrap_or("");
            if !matches!(command, "restrict" | "unrestrict")
                || key.is_empty()
                || parts.next().is_some()
            {
                return Err(bad("roles.sql has a backslash line that is not allowed"));
            }
            if command == "restrict" {
                if restricted.is_some() {
                    return Err(bad("roles.sql has two restrict lines"));
                }
                restricted = Some(key.to_string());
            } else {
                if restricted.as_deref() != Some(key) {
                    return Err(bad("roles.sql has an unrestrict line out of place"));
                }
                restricted = None;
            }
        } else if (ch == 'E' || ch == 'e') && chars.clone().nth(1) == Some('\'') {
            chars.next();
            chars.next();
            let text = read_escape_string(&mut chars)?;
            current.push(Tok::Str(text));
        } else if ch == '\'' {
            chars.next();
            let mut text = String::new();
            loop {
                match chars.next() {
                    Some('\'') if chars.peek() == Some(&'\'') => {
                        chars.next();
                        text.push('\'');
                    }
                    Some('\'') => break,
                    Some(c) => text.push(c),
                    None => return Err(bad("a string never ends")),
                }
            }
            current.push(Tok::Str(text));
        } else if ch == '"' {
            chars.next();
            let mut text = String::new();
            loop {
                match chars.next() {
                    Some('"') if chars.peek() == Some(&'"') => {
                        chars.next();
                        text.push('"');
                    }
                    Some('"') => break,
                    Some(c) => text.push(c),
                    None => return Err(bad("a quoted name never ends")),
                }
            }
            current.push(Tok::Quoted(text));
        } else if ch.is_ascii_digit() {
            let mut digits = String::new();
            while chars.peek().is_some_and(char::is_ascii_digit) {
                digits.extend(chars.next());
            }
            current.push(Tok::Num(digits));
        } else if ch == '-' && chars.clone().nth(1).is_some_and(|c| c.is_ascii_digit()) {
            chars.next();
            let mut digits = String::from("-");
            while chars.peek().is_some_and(char::is_ascii_digit) {
                digits.extend(chars.next());
            }
            current.push(Tok::Num(digits));
        } else if ch == ';' || ch == ',' || ch == '(' || ch == ')' || ch == '=' || ch == '.' {
            chars.next();
            if ch == ';' {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            } else {
                current.push(Tok::Punct(ch));
            }
        } else if ch.is_alphabetic() || ch == '_' || !ch.is_ascii() {
            let mut word = String::new();
            while chars
                .peek()
                .is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == '$' || !c.is_ascii())
            {
                word.extend(chars.next());
            }
            current.push(Tok::Word(word));
        } else {
            return Err(bad(format!("roles.sql has an unexpected character {ch:?}")));
        }
    }
    if !current.is_empty() {
        return Err(bad("a statement in roles.sql has no end"));
    }
    if restricted.is_some() {
        return Err(bad("roles.sql has an unterminated restrict line"));
    }
    Ok(out)
}

fn role_bad() -> CopyError {
    bad("roles.sql is not a copy this Blank reads")
}

fn check_role_name(name: &str) -> Result<(), CopyError> {
    if name.to_ascii_lowercase().starts_with("pg_") || name == "blank_restore" {
        Err(role_bad())
    } else {
        Ok(())
    }
}

fn take_word(tokens: &[Tok], at: &mut usize, word: &str) -> Result<(), CopyError> {
    if tokens.get(*at).is_some_and(|token| token.keyword(word)) {
        *at += 1;
        Ok(())
    } else {
        Err(role_bad())
    }
}

fn take_ident(tokens: &[Tok], at: &mut usize) -> Result<String, CopyError> {
    let name = tokens.get(*at).and_then(Tok::ident).ok_or_else(role_bad)?;
    *at += 1;
    Ok(name)
}

fn take_string(tokens: &[Tok], at: &mut usize) -> Result<String, CopyError> {
    if let Some(Tok::Str(text)) = tokens.get(*at) {
        *at += 1;
        Ok(text.clone())
    } else {
        Err(role_bad())
    }
}

fn role_attrs(tokens: &[Tok], at: &mut usize, allow_super: bool) -> Result<String, CopyError> {
    let mut out = Vec::new();
    while *at < tokens.len() {
        if matches!(tokens[*at], Tok::Punct(',')) {
            *at += 1;
            continue;
        }
        let Tok::Word(word) = &tokens[*at] else {
            return Err(role_bad());
        };
        let word = word.to_ascii_uppercase();
        *at += 1;
        match word.as_str() {
            "NOSUPERUSER" | "NOCREATEDB" | "NOCREATEROLE" | "NOREPLICATION" | "INHERIT"
            | "NOINHERIT" | "CREATEROLE" | "LOGIN" | "NOLOGIN" | "BYPASSRLS" | "NOBYPASSRLS" => {
                out.push(word);
            }
            "SUPERUSER" | "CREATEDB" | "REPLICATION" if allow_super => out.push(word),
            "CONNECTION" => {
                take_word(tokens, at, "LIMIT")?;
                let Some(Tok::Num(limit)) = tokens.get(*at) else {
                    return Err(role_bad());
                };
                *at += 1;
                out.push(format!("CONNECTION LIMIT {limit}"));
            }
            "VALID" => {
                take_word(tokens, at, "UNTIL")?;
                let until = take_string(tokens, at)?;
                out.push(format!("VALID UNTIL {}", crate::quote_literal(&until)));
            }
            _ => return Err(role_bad()),
        }
    }
    if out.is_empty() {
        return Err(role_bad());
    }
    Ok(out.join(" "))
}

struct RoleScript {
    roles: BTreeSet<String>,
    memberships: Vec<Membership>,
    actions: Vec<RoleAction>,
}

fn take_setting_name(tokens: &[Tok], at: &mut usize) -> Result<String, CopyError> {
    let mut name = take_ident(tokens, at)?;
    while matches!(tokens.get(*at), Some(Tok::Punct('.'))) {
        *at += 1;
        name.push('.');
        name.push_str(&take_ident(tokens, at)?);
    }
    Ok(name)
}

enum RoleAction {
    Sql(String),
    Setting { sql: String, name: String },
}

fn read_role_script(sql: &[u8]) -> Result<RoleScript, CopyError> {
    let text = std::str::from_utf8(sql).map_err(|_| role_bad())?;
    let statements = sql_statements(text)?;
    let mut roles = BTreeSet::new();
    for tokens in &statements {
        if let [create, role, name] = tokens.as_slice()
            && create.keyword("CREATE")
            && role.keyword("ROLE")
            && let Some(name) = name.ident()
            && name != "postgres"
        {
            check_role_name(&name)?;
            if !roles.insert(name) {
                return Err(role_bad());
            }
        }
    }
    let mut actions = Vec::new();
    let mut memberships = Vec::new();
    for tokens in &statements {
        let first = tokens.first().ok_or_else(role_bad)?;
        let mut at = 1;
        if first.keyword("SET") {
            let header = tokens.len() == 4
                && matches!(&tokens[1], Tok::Word(word) if matches!(
                    word.as_str(),
                    "default_transaction_read_only"
                        | "client_encoding"
                        | "standard_conforming_strings"
                ))
                && matches!(tokens[2], Tok::Punct('='));
            if !header {
                return Err(role_bad());
            }
        } else if first.keyword("CREATE") {
            take_word(tokens, &mut at, "ROLE")?;
            let name = take_ident(tokens, &mut at)?;
            if at != tokens.len() {
                return Err(role_bad());
            }
            if name != "postgres" {
                actions.push(RoleAction::Sql(format!(
                    "CREATE ROLE {};",
                    crate::quote_identifier(&name)
                )));
            }
        } else if first.keyword("ALTER") {
            take_word(tokens, &mut at, "ROLE")?;
            let name = take_ident(tokens, &mut at)?;
            if name == "postgres" {
                take_word(tokens, &mut at, "WITH")?;
                role_attrs(tokens, &mut at, true)?;
                continue;
            }
            check_role_name(&name)?;
            if !roles.contains(&name) {
                return Err(role_bad());
            }
            if tokens.get(at).is_some_and(|token| token.keyword("WITH")) {
                at += 1;
                let attrs = role_attrs(tokens, &mut at, false)?;
                actions.push(RoleAction::Sql(format!(
                    "ALTER ROLE {} WITH {attrs};",
                    crate::quote_identifier(&name)
                )));
            } else {
                let in_database = if tokens.get(at).is_some_and(|token| token.keyword("IN")) {
                    at += 1;
                    take_word(tokens, &mut at, "DATABASE")?;
                    if take_ident(tokens, &mut at)? != "blank" {
                        return Err(role_bad());
                    }
                    take_word(tokens, &mut at, "SET")?;
                    true
                } else {
                    take_word(tokens, &mut at, "SET")?;
                    false
                };
                let setting = take_setting_name(tokens, &mut at)?;
                take_word(tokens, &mut at, "TO")?;
                let mut values = Vec::new();
                loop {
                    let Some(Tok::Str(value)) = tokens.get(at) else {
                        return Err(role_bad());
                    };
                    values.push(crate::quote_literal(value));
                    at += 1;
                    if !matches!(tokens.get(at), Some(Tok::Punct(','))) {
                        break;
                    }
                    at += 1;
                }
                if at != tokens.len() {
                    return Err(role_bad());
                }
                let sql = format!(
                    "ALTER ROLE {}{}SET {} TO {};",
                    crate::quote_identifier(&name),
                    if in_database {
                        " IN DATABASE \"blank\""
                    } else {
                        ""
                    },
                    crate::quote_identifier(&setting),
                    values.join(", ")
                );
                actions.push(RoleAction::Setting { sql, name: setting });
            }
        } else if first.keyword("COMMENT") {
            take_word(tokens, &mut at, "ON")?;
            take_word(tokens, &mut at, "ROLE")?;
            let name = take_ident(tokens, &mut at)?;
            take_word(tokens, &mut at, "IS")?;
            let text = take_string(tokens, &mut at)?;
            check_role_name(&name)?;
            if at != tokens.len() || !roles.contains(&name) {
                return Err(role_bad());
            }
            actions.push(RoleAction::Sql(format!(
                "COMMENT ON ROLE {} IS {};",
                crate::quote_identifier(&name),
                crate::quote_literal(&text)
            )));
        } else if first.keyword("GRANT") {
            let grant = read_grant(tokens).map_err(|_| role_bad())?;
            if grant.role == "pg_signal_backend" {
                if grant.member != "org" {
                    return Err(role_bad());
                }
            } else {
                check_role_name(&grant.role)?;
                if !roles.contains(&grant.role) {
                    return Err(role_bad());
                }
            }
            check_role_name(&grant.member)?;
            if !roles.contains(&grant.member) {
                return Err(role_bad());
            }
            if grant.grantor != "postgres" {
                check_role_name(&grant.grantor)?;
                if !roles.contains(&grant.grantor) {
                    return Err(role_bad());
                }
            }
            let flag = |yes: bool| if yes { "TRUE" } else { "FALSE" };
            actions.push(RoleAction::Sql(format!(
                "GRANT {} TO {} WITH ADMIN {}, INHERIT {}, SET {} GRANTED BY {};",
                crate::quote_identifier(&grant.role),
                crate::quote_identifier(&grant.member),
                flag(grant.admin),
                flag(grant.inherit),
                flag(grant.set),
                crate::quote_identifier(&grant.grantor)
            )));
            memberships.push(grant);
        } else {
            return Err(role_bad());
        }
    }
    Ok(RoleScript {
        roles,
        memberships,
        actions,
    })
}

async fn apply_role_actions(
    port: u16,
    password: &str,
    script: &RoleScript,
) -> Result<String, CopyError> {
    let pool = role_pool(port, "postgres", crate::SUPERUSER, password).await?;
    sqlx::query("CREATE DATABASE blank")
        .execute(&pool)
        .await
        .map_err(|_| role_bad())?;
    for action in &script.actions {
        let sql = match action {
            RoleAction::Sql(sql) => sql,
            RoleAction::Setting { sql, name } => {
                let context: Option<String> = sqlx::query_scalar(
                    "SELECT context FROM pg_catalog.pg_settings WHERE lower(name) = lower($1)",
                )
                .bind(name)
                .fetch_optional(&pool)
                .await
                .map_err(|_| role_bad())?;
                if context.as_deref() != Some("user") {
                    return Err(role_bad());
                }
                sql
            }
        };
        sqlx::raw_sql(AssertSqlSafe(sql.clone()))
            .execute(&pool)
            .await
            .map_err(|_| role_bad())?;
    }
    let restore_password = crate::random_password();
    let create = format!(
        "CREATE ROLE blank_restore LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION BYPASSRLS PASSWORD {}",
        crate::quote_literal(&restore_password)
    );
    sqlx::query(AssertSqlSafe(create))
        .execute(&pool)
        .await
        .map_err(|_| role_bad())?;
    for role in &script.roles {
        let grant = format!(
            "GRANT {} TO blank_restore WITH INHERIT TRUE, SET TRUE",
            crate::quote_identifier(role)
        );
        sqlx::query(AssertSqlSafe(grant))
            .execute(&pool)
            .await
            .map_err(|_| role_bad())?;
    }
    sqlx::query("ALTER DATABASE blank OWNER TO blank_restore")
        .execute(&pool)
        .await
        .map_err(|_| role_bad())?;
    pool.close().await;
    Ok(restore_password)
}

async fn verify_restored(
    port: u16,
    password: &str,
    manifest: &CopyManifest,
    script: &RoleScript,
) -> Result<(), CopyError> {
    let pool = role_pool(port, "blank", "blank_restore", password).await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| CopyError::Failed(format!("take a check connection: {error}")))?;
    let actual = table_counts(&mut conn, CopyKind::Full).await?;
    check_tables(&manifest.tables, &actual)?;
    let actual: BTreeSet<String> = sqlx::query_scalar(
        "SELECT rolname FROM pg_catalog.pg_roles \
         WHERE oid >= 16384 AND rolname <> 'blank_restore'",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| CopyError::Failed(format!("read the restored roles: {error}")))?
    .into_iter()
    .collect();
    if let Some(missing) = script.roles.difference(&actual).next() {
        return Err(CopyError::Mismatch(format!("role {missing} is missing")));
    }
    if let Some(extra) = actual.difference(&script.roles).next() {
        return Err(CopyError::Mismatch(format!("role {extra} is extra")));
    }
    check_memberships(&mut conn, &script.memberships).await
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Membership {
    role: String,
    member: String,
    grantor: String,
    admin: bool,
    inherit: bool,
    set: bool,
}

fn next_ident(tokens: &[Tok], at: &mut usize) -> Result<String, CopyError> {
    let name = tokens
        .get(*at)
        .and_then(Tok::ident)
        .ok_or_else(|| CopyError::Mismatch("roles.sql has an unreadable grant".to_string()))?;
    *at += 1;
    Ok(name)
}

fn take_grant_flag(tokens: &[Tok], at: &mut usize, default: bool) -> bool {
    let value = match tokens.get(*at) {
        Some(token) if token.keyword("TRUE") || token.keyword("OPTION") => true,
        Some(token) if token.keyword("FALSE") => false,
        _ => return default,
    };
    *at += 1;
    value
}

fn read_grant(tokens: &[Tok]) -> Result<Membership, CopyError> {
    let bad = || CopyError::Mismatch("roles.sql has an unreadable grant".to_string());
    if !tokens.first().is_some_and(|token| token.keyword("GRANT")) {
        return Err(bad());
    }
    let mut at = 1;
    let role = next_ident(tokens, &mut at)?;
    if !tokens.get(at).is_some_and(|token| token.keyword("TO")) {
        return Err(bad());
    }
    at += 1;
    let member = next_ident(tokens, &mut at)?;
    let mut m = Membership {
        role,
        member,
        grantor: "postgres".to_string(),
        admin: false,
        inherit: true,
        set: true,
    };
    while at < tokens.len() {
        let token = &tokens[at];
        if token.keyword("WITH") || matches!(token, Tok::Punct(',')) {
            at += 1;
        } else if token.keyword("ADMIN") {
            at += 1;
            m.admin = take_grant_flag(tokens, &mut at, true);
        } else if token.keyword("INHERIT") {
            at += 1;
            m.inherit = take_grant_flag(tokens, &mut at, true);
        } else if token.keyword("SET") {
            at += 1;
            m.set = take_grant_flag(tokens, &mut at, true);
        } else if token.keyword("GRANTED") {
            at += 1;
            if !tokens.get(at).is_some_and(|token| token.keyword("BY")) {
                return Err(bad());
            }
            at += 1;
            m.grantor = next_ident(tokens, &mut at)?;
        } else {
            return Err(bad());
        }
    }
    Ok(m)
}

async fn check_memberships(
    conn: &mut PgConnection,
    memberships: &[Membership],
) -> Result<(), CopyError> {
    let expected: HashSet<Membership> = memberships.iter().cloned().collect();
    let rows: Vec<(String, String, String, bool, bool, bool)> = sqlx::query_as(
        "SELECT r.rolname, m.rolname, g.rolname, am.admin_option, am.inherit_option, am.set_option \
         FROM pg_catalog.pg_auth_members am \
         JOIN pg_catalog.pg_roles r ON r.oid = am.roleid \
         JOIN pg_catalog.pg_roles m ON m.oid = am.member \
         JOIN pg_catalog.pg_roles g ON g.oid = am.grantor \
         WHERE (r.oid >= 16384 OR m.oid >= 16384) AND m.rolname <> 'blank_restore'",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| CopyError::Failed(format!("read the restored memberships: {error}")))?;
    let actual: HashSet<Membership> = rows
        .into_iter()
        .map(|(role, member, grantor, admin, inherit, set)| Membership {
            role,
            member,
            grantor,
            admin,
            inherit,
            set,
        })
        .collect();
    if let Some(missing) = expected.difference(&actual).next() {
        return Err(CopyError::Mismatch(format!(
            "the membership of {} in {} is missing or different",
            missing.member, missing.role
        )));
    }
    if let Some(extra) = actual.difference(&expected).next() {
        return Err(CopyError::Mismatch(format!(
            "the membership of {} in {} is extra",
            extra.member, extra.role
        )));
    }
    Ok(())
}

fn check_tables(
    expected: &BTreeMap<String, i64>,
    actual: &BTreeMap<String, i64>,
) -> Result<(), CopyError> {
    for (name, rows) in expected {
        match actual.get(name) {
            None => return Err(CopyError::Mismatch(format!("table {name} is missing"))),
            Some(got) if got != rows => {
                return Err(CopyError::Mismatch(format!(
                    "table {name} has {got} rows, not {rows}"
                )));
            }
            Some(_) => {}
        }
    }
    if let Some(extra) = actual.keys().find(|name| !expected.contains_key(*name)) {
        return Err(CopyError::Mismatch(format!("table {extra} is extra")));
    }
    Ok(())
}

struct RemoveDirOnDrop(PathBuf);

impl Drop for RemoveDirOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn check_destination(workspace: &Path) -> Result<(), CopyError> {
    match fs::metadata(workspace) {
        Ok(meta) if meta.is_dir() => {
            let entries = fs::read_dir(workspace).map_err(|error| {
                CopyError::Failed(format!("look at {}: {error}", workspace.display()))
            })?;
            if entries.into_iter().next().is_some() {
                Err(CopyError::NotEmpty(workspace.to_path_buf()))
            } else {
                Ok(())
            }
        }
        Ok(_) => Err(CopyError::NotEmpty(workspace.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(CopyError::Failed(format!(
            "look at {}: {error}",
            workspace.display()
        ))),
    }
}

/// Flushes every file under `root` to disk, except the database's own folder, which
/// `initdb --sync-only` flushes.
fn sync_files(root: &Path, stop: &CopyStop) -> Result<(), CopyError> {
    fn sync_dir(dir: &Path, stop: &CopyStop) -> Result<(), CopyError> {
        check_stop(stop)?;
        let mut entries = fs::read_dir(dir)
            .and_then(|listing| listing.collect::<Result<Vec<_>, _>>())
            .map_err(|error| CopyError::Failed(format!("read the restored files: {error}")))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let kind = entry
                .file_type()
                .map_err(|error| CopyError::Failed(format!("look at a restored file: {error}")))?;
            if kind.is_dir() {
                sync_dir(&path, stop)?;
            } else if kind.is_file() {
                let file = File::open(&path).map_err(|error| {
                    CopyError::Failed(format!("open a restored file to flush it: {error}"))
                })?;
                file.sync_all().map_err(|error| {
                    CopyError::Failed(format!("flush a restored file to disk: {error}"))
                })?;
            }
        }
        if let Ok(dir) = File::open(dir) {
            let _ = dir.sync_all();
        }
        Ok(())
    }
    let entries = fs::read_dir(root)
        .and_then(|listing| listing.collect::<Result<Vec<_>, _>>())
        .map_err(|error| CopyError::Failed(format!("read the restored folder: {error}")))?;
    for entry in entries {
        check_stop(stop)?;
        let kind = entry
            .file_type()
            .map_err(|error| CopyError::Failed(format!("look at the restored folder: {error}")))?;
        if kind.is_dir() {
            if entry.file_name() == "data" {
                continue;
            }
            sync_dir(&entry.path(), stop)?;
        } else if kind.is_file() {
            let file = File::open(entry.path()).map_err(|error| {
                CopyError::Failed(format!("open a restored file to flush it: {error}"))
            })?;
            file.sync_all().map_err(|error| {
                CopyError::Failed(format!("flush a restored file to disk: {error}"))
            })?;
        }
    }
    if let Ok(dir) = File::open(root) {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn flush_restored(staging: &Path, install_dir: &Path, stop: &CopyStop) -> Result<(), CopyError> {
    let bin = pg_bin_dir(install_dir)?;
    let mut sync = Command::new(bin.join("initdb"));
    sync.arg("--sync-only")
        .arg("-D")
        .arg(staging.join("data"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = run_program(sync, Some(stop), "flush the restored database")?;
    if !out.status.success() {
        return Err(CopyError::Failed(format!(
            "flush the restored database failed: {}",
            why(&out)
        )));
    }
    sync_files(staging, stop)?;
    if let Some(parent) = staging.parent().filter(|p| !p.as_os_str().is_empty())
        && let Ok(dir) = File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// What a copy is opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyUse {
    /// The business goes on here. What was approved for a later time still happens.
    Move,
    /// It is a backup, or a copy beside the business. Nothing runs by itself in it: what was
    /// approved for a later time waits on Today again.
    Backup,
}

/// Puts the actions that wait for their time back on Today. A copy from before there were any
/// is left as it is.
async fn actions_wait_again(port: u16, password: &str) -> Result<(), CopyError> {
    let pool = admin_pool(port, "blank", password).await?;
    let sql = format!(
        "DO $$ BEGIN \
            IF EXISTS (SELECT 1 FROM pg_catalog.pg_attribute \
                        WHERE attrelid = to_regclass('blank_core.proposals') \
                          AND attname = 'run_at' AND NOT attisdropped) \
            THEN {}; END IF; END $$",
        crate::scheduled::WAIT_AGAIN
    );
    let done = sqlx::raw_sql(AssertSqlSafe(sql)).execute(&pool).await;
    pool.close().await;
    done.map(drop)
        .map_err(|error| CopyError::Failed(format!("put the copy's actions on Today: {error}")))
}

/// Brings a copy back into a workspace folder that does not exist or is empty.
pub fn restore_copy(
    copy_path: &Path,
    workspace: &Path,
    install_dir: &Path,
    max_bytes: u64,
    stop: &CopyStop,
    copy_use: CopyUse,
    mut progress: impl FnMut(CopyProgress),
) -> Result<CopyManifest, CopyError> {
    check_destination(workspace)?;
    let staging = temp_beside(workspace, "restore")?;
    progress(CopyProgress::Records);
    let manifest = unpack_copy(copy_path, &staging, max_bytes, stop, &mut progress)?;
    let _cleanup = RemoveDirOnDrop(staging.clone());
    progress(CopyProgress::Checking);
    restore_database(&staging, install_dir, &manifest, stop, copy_use, |_| {})?;
    check_stop(stop)?;
    fs::remove_dir_all(staging.join(".copy"))
        .map_err(|error| CopyError::Failed(format!("clean the building folder: {error}")))?;
    flush_restored(&staging, install_dir, stop)?;
    check_stop(stop)?;
    check_destination(workspace)?;
    if workspace.exists() {
        fs::remove_dir(workspace)
            .map_err(|error| CopyError::Failed(format!("clear the empty folder: {error}")))?;
    }
    fs::rename(&staging, workspace)
        .map_err(|error| CopyError::Failed(format!("move the workspace into place: {error}")))?;
    if let Some(parent) = workspace.parent().filter(|p| !p.as_os_str().is_empty())
        && let Ok(dir) = File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_names_stay_in_their_places() {
        assert!(matches!(
            parse_entry_name("manifest.json"),
            Ok(CopyEntry::Manifest)
        ));
        assert!(matches!(
            parse_entry_name("roles.sql"),
            Ok(CopyEntry::Roles)
        ));
        assert!(matches!(
            parse_entry_name("workspace.dump"),
            Ok(CopyEntry::Dump)
        ));
        assert!(matches!(
            parse_entry_name("owner/threads"),
            Ok(CopyEntry::OwnerRows(table)) if table == "threads"
        ));
        for bad in ["owner.sql", "owner/", "owner/foreign", "owner/Threads"] {
            assert!(
                matches!(parse_entry_name(bad), Err(CopyError::BadCopy(_))),
                "{bad}"
            );
        }
        assert!(matches!(
            parse_entry_name("files.json"),
            Ok(CopyEntry::FilesJson)
        ));
        assert!(matches!(
            parse_entry_name("files/a/b c/é😀.txt"),
            Ok(CopyEntry::File(path)) if path == "a/b c/é😀.txt"
        ));
        for bad in [
            "/etc/passwd",
            "../manifest.json",
            "files/../x",
            "files/a/../../x",
            "files/",
            "files//a",
            "files/./a",
            "other",
        ] {
            assert!(parse_entry_name(bad).is_err(), "{bad}");
        }
    }
}
