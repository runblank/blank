use anyhow::Context;
use postgresql_embedded::{PostgreSQL, SettingsBuilder, Status, VersionReq};
use rand::RngExt;
use rand::distr::Alphanumeric;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::{AssertSqlSafe, ConnectOptions, PgPool};
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::runtime::Runtime;

mod acts;
mod audit;
mod backup;
mod dry_run;
mod edits;
mod facts;
mod finds;
mod history;
mod lists;
mod looks;
mod mail;
mod mail_readings;
mod mail_suggestions;
mod migrations;
mod org_schema;
mod owner;
mod people;
mod preview;

mod pages;
mod views;

mod own_sql;
mod proposals;
mod scheduled;
mod settings;
mod sheets;
mod sidebar;
mod turns;
mod whatsapp;
mod workspace;

pub use acts::ActChanged;
pub use audit::AuditEntry;
pub use backup::backup_minute;
pub use dry_run::{
    ChangeKind, CheckOutcome, CheckResult, DryRun, DryRunCheck, DryRunFailure, DryRunStep,
    SchemaChange, Screen, ScreenContent, ScreenProblem, ScreenView, ScreenWorkspace,
    WHATSAPP_BY_HAND,
};
pub use edits::{HandChanged, LinkChoice, LinkOptions, NOT_ALLOWED, NOT_SAVED};
pub use facts::{Fact, FactOutcome, FactStatus, NewFact};
pub use finds::{ColumnValues, FindError, ListFind};
pub use looks::LookArranged;
pub use mail::{
    MailAccount, MailAttachment, MailAttachmentSource, MailBatchOutcome, MailFolder, MailKind,
    MailMessage, MailParty, MailRecordMatch, MailReplySource, MailThreadFound, MailThreadLine,
    MailThreadPage, NewAttachment, NewMail, NewMailBatch,
};
pub use mail_readings::{
    MailAddressPermission, MailAddressThreads, MailBesideInfo, MailReadingHolder, MailReadingQueued,
};
pub use mail_suggestions::{MailSuggestion, MailSuggestionAdded, MailSuggestionStatus};
pub use migrations::{Migration, MigrationProposal, MigrationStatus, Outcome};
pub use org_schema::SchemaItem;
pub use owner::{Account, OwnerClaim};
pub use people::{Arrival, ComeInRefusal, Person, PersonState, Standing};
pub use proposals::{DecisionOutcome, NewProposal, Proposal, ProposalStatus, WaitingSetup};
pub use scheduled::{
    Action, ActionAgreed, ActionAsked, ActionEnd, ActionPart, ActionRow, ActionTime, DueAction,
    DueWork, FileBack, Stop,
};
pub use sidebar::SidebarMoved;
pub use turns::{NewTurn, Now, TurnEnd, TurnWork};
pub use views::{
    BoardColumnAsk, BoardColumnMore, BoardNarrow, CalendarDayAsk, CalendarDayMore, CalendarNarrow,
    ListNarrow,
};
pub use whatsapp::about::WHATSAPP_ABOUT;
pub use whatsapp::audience::WhatsAppListColumns;
pub use whatsapp::begins::WhatsAppBegins;
pub use whatsapp::chat_readings::WhatsAppReadingEnd;
pub use whatsapp::choices::{WhatsAppChoice, WhatsAppSentByMeta};
pub use whatsapp::going_out::{WhatsAppRoom, WhatsAppTurn, WhatsAppTurns};
pub use whatsapp::records::{WhatsAppRecord, WhatsAppRecordValue};
pub use whatsapp::rest::WhatsAppRest;
pub use whatsapp::standing_still::WhatsAppGoing;
pub use whatsapp::today::{WhatsAppDecision, WhatsAppRefused, WhatsAppWaiting};
pub use whatsapp::{
    Stored, StoredObject, WHATSAPP_ASKED, WhatsAppAccount, WhatsAppAnswerList, WhatsAppAnswerValue,
    WhatsAppAnswerValues, WhatsAppAnswering, WhatsAppAudience, WhatsAppAudienceOf,
    WhatsAppAudiencePage, WhatsAppAudiencePerson, WhatsAppBeside, WhatsAppBy, WhatsAppCall,
    WhatsAppCallDay, WhatsAppCalled, WhatsAppCalls, WhatsAppCampaign, WhatsAppCampaignCounted,
    WhatsAppCampaignPerson, WhatsAppCampaigns, WhatsAppChat, WhatsAppChatLine, WhatsAppChats,
    WhatsAppContact, WhatsAppCostDay, WhatsAppCounted, WhatsAppCounts, WhatsAppDays, WhatsAppEvent,
    WhatsAppFigure, WhatsAppFigures, WhatsAppFiguresKept, WhatsAppFiguresOf, WhatsAppFile,
    WhatsAppFileOf, WhatsAppFind, WhatsAppFirst, WhatsAppFlow, WhatsAppFlowAnswer, WhatsAppGroup,
    WhatsAppGroupReport, WhatsAppGroupSaid, WhatsAppGroupTold, WhatsAppHome, WhatsAppInCatalog,
    WhatsAppInGroup, WhatsAppLine, WhatsAppLines, WhatsAppLink, WhatsAppLinkPerson, WhatsAppLinks,
    WhatsAppList, WhatsAppListed, WhatsAppLost, WhatsAppMember, WhatsAppMessage,
    WhatsAppMessageDay, WhatsAppMoved, WhatsAppNewColumn, WhatsAppNotAllowed, WhatsAppNumber,
    WhatsAppOrderList, WhatsAppOrderRow, WhatsAppOrdered, WhatsAppPage, WhatsAppPart,
    WhatsAppPayment, WhatsAppPaymentAccount, WhatsAppPerson, WhatsAppPhoneList, WhatsAppPlace,
    WhatsAppProduct, WhatsAppProductAtMeta, WhatsAppProductColumns, WhatsAppProductList,
    WhatsAppProductPicture, WhatsAppProductRow, WhatsAppReport, WhatsAppReported, WhatsAppRow,
    WhatsAppStatus, WhatsAppTaken, WhatsAppTemplate, WhatsAppTemplateAtMeta, WhatsAppTemplateDay,
    WhatsAppTemplateGroup, WhatsAppWith,
};
pub use workspace::{MOST_READ_ROWS, ReadOutcome, ReadRows};

/// The newest PostgreSQL 17 release available from the server archive.
const POSTGRESQL_VERSION: &str = "=17.12.0";
/// Makes every view in the org schema run with the rights of whoever reads it.
pub(crate) const ENSURE_VIEWS: &str = "DO $do$ DECLARE v record; BEGIN \
    FOR v IN SELECT c.oid::regclass AS name FROM pg_catalog.pg_class c \
      WHERE c.relnamespace = 'org'::regnamespace AND c.relkind = 'v' \
        AND (c.reloptions IS NULL OR NOT (c.reloptions @> ARRAY['security_invoker=true'])) \
        AND (pg_catalog.pg_has_role(current_user, c.relowner, 'USAGE') \
             OR (SELECT rolsuper FROM pg_catalog.pg_roles WHERE rolname = current_user)) \
    LOOP EXECUTE format('ALTER VIEW %s SET (security_invoker = true)', v.name); \
    END LOOP; END $do$";
const SUPERUSER: &str = "postgres";
/// The file that is locked while a workspace folder is open.
const LOCK_FILE: &str = "blank.lock";
/// How long a connection may sit idle before it is let go.
const IDLE_TIMEOUT: Duration = Duration::from_secs(3 * 60);
/// Postgres connections allowed at once: 25 people at four each, Blank's own pools, and
/// room for superuser and maintenance sessions.
const MAX_CONNECTIONS: u32 = 160;

/// Where the database lives on disk.
pub struct DbConfig {
    /// The PostgreSQL programs (downloaded once, shared by every run).
    pub install_dir: PathBuf,
    /// This workspace's own files: `data/` (the cluster) and the superuser password file.
    pub state_dir: PathBuf,
    /// The login to open the workspace as. `None` is the first person, `admin`.
    pub person: Option<String>,
    /// Whether this server runs on a machine of its own for a business.
    pub on_machine: bool,
    /// Whether this workspace is a throwaway preview, which keeps Postgres quick and small.
    pub preview: bool,
}

impl DbConfig {
    /// The normal locations for an app id such as "dev.blank.app":
    /// `<dirs::data_dir()>/<app_id>/postgres` and `<dirs::data_dir()>/<app_id>/workspace`.
    pub fn for_app(app_id: &str) -> anyhow::Result<Self> {
        let data_dir = dirs::data_dir().context("find the user data directory")?;
        let app_dir = data_dir.join(app_id);
        Ok(Self {
            install_dir: app_dir.join("postgres"),
            state_dir: app_dir.join("workspace"),
            person: None,
            on_machine: false,
            preview: false,
        })
    }
}

/// A running local PostgreSQL server and the ways into it. Cheap to clone.
#[derive(Clone)]
pub struct Database {
    inner: Arc<Inner>,
    /// The login this handle works as.
    person: String,
    lease: Arc<PersonLease>,
}

/// One login's pool, shared by every handle for that login while they live.
struct PersonLease {
    inner: Arc<Inner>,
    person: String,
    pool: PgPool,
}

/// The pool a login's handles share and the handle-lifetime marker that keeps it.
struct PersonSlot {
    lease: Weak<PersonLease>,
}

impl Drop for PersonLease {
    fn drop(&mut self) {
        {
            let mut people = self.inner.people.lock().unwrap();
            if let Some(slot) = people.get(&self.person)
                && std::ptr::eq(slot.lease.as_ptr(), self as *const PersonLease)
            {
                people.remove(&self.person);
            }
        }
        let pool = self.pool.clone();
        self.inner
            .runtime()
            .handle()
            .spawn(async move { pool.close().await });
    }
}

struct Inner {
    runtime: Option<Runtime>,
    postgresql: Mutex<Option<PostgreSQL>>,
    core: PgPool,
    admin: PgPool,
    port: u16,
    /// The time zone every session uses.
    time_zone: String,
    /// Held while anything is written to the org side, so one change is applied at a time.
    org_writes: tokio::sync::Mutex<()>,
    /// Held while the server runs, so no other program opens the same folder.
    folder_lock: Mutex<Option<std::fs::File>>,
    /// Open logins' pools, looked up when a handle asks for the same person again.
    people: Mutex<HashMap<String, PersonSlot>>,
    /// Held while a person's pool is being made, so two handles never race for a password.
    opens: tokio::sync::Mutex<()>,
}

impl Database {
    /// Starts the server (downloading and initialising it on first run), prepares the
    /// database and roles, and connects. Blocks the calling thread until ready.
    /// Must not be called from inside a Tokio runtime. Only one program can have a
    /// workspace folder open; a second start on the same folder fails and leaves the
    /// first one alone.
    pub fn start(config: DbConfig) -> anyhow::Result<Database> {
        if tokio::runtime::Handle::try_current().is_ok() {
            anyhow::bail!("Database::start must not be called from inside a Tokio runtime");
        }

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("blank-db")
            .enable_all()
            .build()
            .context("start the database runtime")?;

        let DbConfig {
            install_dir,
            state_dir,
            person,
            on_machine,
            preview,
        } = config;
        let person = person.unwrap_or_else(|| "admin".to_string());
        std::fs::create_dir_all(&state_dir)
            .with_context(|| format!("create {}", state_dir.display()))?;
        let folder_lock = lock_folder(&state_dir)?;
        std::fs::create_dir_all(&install_dir)
            .with_context(|| format!("create {}", install_dir.display()))?;

        let password_file = state_dir.join("superuser.pwd");
        let password = load_or_create_password(&password_file)?;
        let data_dir = state_dir.join("data");

        let mut builder = SettingsBuilder::new()
            .version(VersionReq::parse(POSTGRESQL_VERSION)?)
            .installation_dir(install_dir)
            .data_dir(&data_dir)
            .password_file(&password_file)
            .host("127.0.0.1")
            .port(0)
            .username(SUPERUSER)
            .password(&password)
            .temporary(false)
            .config("listen_addresses", "127.0.0.1")
            .config(
                "max_connections",
                if preview {
                    "24".to_string()
                } else {
                    MAX_CONNECTIONS.to_string()
                },
            );
        if on_machine {
            builder = builder.config("temp_file_limit", "1GB");
        }
        // The crate starts Postgres with `-F`, so that a change is over before it is on the
        // disk. What is said after that holds.
        if !preview {
            builder = builder.config("fsync", "on");
        } else {
            builder = builder
                .config("fsync", "off")
                .config("synchronous_commit", "off")
                .config("full_page_writes", "off")
                .config("shared_buffers", "16MB");
        }
        let settings = builder.build();

        let superuser_password = password;
        let started = runtime.block_on(async move {
            let mut postgresql = PostgreSQL::new(settings);
            tracing::info!("Preparing local Postgres server");
            postgresql
                .setup()
                .await
                .context("set up local Postgres server")?;

            if data_dir.join("postmaster.pid").exists() {
                tracing::info!("Stopping an earlier Postgres server for this data folder");
                let _ = postgresql.stop().await;
            }

            if !preview {
                let programs = postgresql.settings().binary_dir();
                write_to_disk_once(&programs, &data_dir);
            }

            tracing::info!("Starting local Postgres server");
            postgresql
                .start()
                .await
                .context("start local Postgres server")?;
            tracing::info!(
                port = postgresql.settings().port,
                "Local Postgres server is running"
            );

            let (core_password, person_password, time_zone) =
                prepare_database(&postgresql, &superuser_password, &person).await?;
            let port = postgresql.settings().port;
            let core =
                connect_role(port, "blank_core", &core_password, &time_zone, IDLE_TIMEOUT).await?;
            let admin = connect_superuser(port, "blank", &superuser_password).await?;
            tracing::info!(time_zone = %time_zone, "Sessions use the computer's time zone");
            tracing::info!(person = %person, "Connected the blank_core and person pools");
            own_sql::apply(&core)
                .await
                .context("apply Blank's own SQL files")?;
            people::open_blank_functions(&admin).await?;
            let org =
                connect_role(port, &person, &person_password, &time_zone, IDLE_TIMEOUT).await?;
            Ok::<_, anyhow::Error>((postgresql, core, admin, org, person, time_zone, port))
        })?;
        let (postgresql, core, admin, org, person, time_zone, port) = started;
        let inner = Arc::new(Inner {
            runtime: Some(runtime),
            postgresql: Mutex::new(Some(postgresql)),
            core,
            admin,
            port,
            time_zone,
            org_writes: tokio::sync::Mutex::new(()),
            folder_lock: Mutex::new(Some(folder_lock)),
            people: Mutex::new(HashMap::new()),
            opens: tokio::sync::Mutex::new(()),
        });
        let lease = Arc::new(PersonLease {
            inner: inner.clone(),
            person: person.clone(),
            pool: org,
        });
        inner.people.lock().unwrap().insert(
            person.clone(),
            PersonSlot {
                lease: Arc::downgrade(&lease),
            },
        );
        Ok(Database {
            inner,
            person,
            lease,
        })
    }

    /// Pool connected as role `blank_core`: Blank's own records.
    pub fn core(&self) -> &PgPool {
        &self.inner.core
    }

    /// Pool connected as the person using Blank: the only way SQL written by an AI is ever run.
    pub fn org(&self) -> &PgPool {
        &self.lease.pool
    }

    /// The login the workspace is open as.
    pub fn person(&self) -> &str {
        &self.person
    }

    /// Whether the person using Blank may ask the AI: whether their login is in the group
    /// `ai`, as their own connection sees it.
    pub fn ai_allowed(&self) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let allowed: bool =
                sqlx::query_scalar("SELECT pg_has_role(session_user, 'ai', 'USAGE')")
                    .fetch_one(db.org())
                    .await
                    .context("ask whether the person may ask the AI")?;
            Ok(allowed)
        })
    }

    /// The time zone times and dates are shown in, as the tz database names it.
    pub fn time_zone(&self) -> &str {
        &self.inner.time_zone
    }

    /// Runs a future on the database's own Tokio runtime. The returned future can be
    /// awaited from any executor (the UI does not run on Tokio).
    pub fn spawn<F, T>(&self, future: F) -> impl Future<Output = anyhow::Result<T>> + Send + 'static
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let handle = self.inner.runtime().handle().clone();
        async move { Ok(handle.spawn(future).await?) }
    }

    /// Runs fallible work on the database runtime. The returned future can be awaited from any executor.
    pub(crate) fn run<F, T>(
        &self,
        work: F,
    ) -> impl Future<Output = anyhow::Result<T>> + Send + 'static
    where
        F: Future<Output = anyhow::Result<T>> + Send + 'static,
        T: Send + 'static,
    {
        let spawned = self.spawn(work);
        async move { spawned.await? }
    }

    /// Runs a future on the database's runtime and waits for it. Not for the UI thread.
    pub fn block_on<F: Future>(&self, future: F) -> F::Output {
        self.inner.runtime().block_on(future)
    }

    /// Closes every person's connections and stops the server, for every handle of this
    /// workspace. Stopping from a second person's handle does the same as from the first.
    /// Also attempted when the last clone is dropped.
    pub fn stop(&self) -> anyhow::Result<()> {
        self.inner.stop()
    }
}

/// Closes a connection that ran AI-written SQL instead of returning it to the pool. The work
/// on it is already committed or rolled back, so a failure here is only logged.
pub(crate) async fn close_quietly(conn: sqlx::pool::PoolConnection<sqlx::Postgres>) {
    if let Err(error) = conn.close().await {
        tracing::warn!(%error, "could not close an org connection");
    }
}

impl Inner {
    fn runtime(&self) -> &Runtime {
        self.runtime
            .as_ref()
            .expect("the database runtime is available until the database is dropped")
    }

    fn stop(&self) -> anyhow::Result<()> {
        let postgresql = self.postgresql.lock().unwrap().take();
        let Some(postgresql) = postgresql else {
            return Ok(());
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            drop(postgresql);
            drop(self.folder_lock.lock().unwrap().take());
            return Ok(());
        }
        let people = self.people.lock().unwrap().drain().collect::<Vec<_>>();
        self.runtime().block_on(async move {
            self.core.close().await;
            self.admin.close().await;
            for (_, slot) in people {
                if let Some(lease) = slot.lease.upgrade() {
                    lease.pool.close().await;
                }
            }
            if postgresql.status() == Status::Started {
                postgresql
                    .stop()
                    .await
                    .context("stop local Postgres server")?;
            }
            Ok::<_, anyhow::Error>(())
        })?;
        drop(self.folder_lock.lock().unwrap().take());
        tracing::info!("Stopped local Postgres server");
        Ok(())
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let _ = self.stop();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// Has the system write down what Postgres left to it when it last ran on this folder without
/// waiting for the disk. From then on Postgres looks after that itself.
fn write_to_disk_once(programs: &Path, data_dir: &Path) {
    // Postgres keeps here what it was last started with.
    let started = std::fs::read_to_string(data_dir.join("postmaster.opts"));
    if started.map_or(true, |with| with.contains("fsync=on")) {
        return;
    }
    let written = std::process::Command::new(programs.join("initdb"))
        .arg("--sync-only")
        .arg("-D")
        .arg(data_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if !written.is_ok_and(|status| status.success()) {
        tracing::warn!("what Postgres wrote before could not be put on the disk at once");
    }
}

/// Locks the workspace folder for this program. The lock is let go when the file is
/// dropped, and by the operating system if the program dies.
fn lock_folder(state_dir: &Path) -> anyhow::Result<std::fs::File> {
    let path = state_dir.join(LOCK_FILE);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .with_context(|| format!("open {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            anyhow::bail!("This workspace is already open in another copy of Blank.")
        }
        Err(std::fs::TryLockError::Error(error)) => {
            Err(error).with_context(|| format!("lock {}", path.display()))
        }
    }
}

fn load_or_create_password(path: &Path) -> anyhow::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(password) => Ok(password.trim().to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let password = random_password();
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options
                .open(path)
                .with_context(|| format!("create {}", path.display()))?;
            file.write_all(password.as_bytes())
                .with_context(|| format!("write {}", path.display()))?;
            Ok(password)
        }
        Err(error) => Err(error).with_context(|| format!("read {}", path.display())),
    }
}

fn random_password() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

/// Names the computer's own time zone may go by in the tz database, such as
/// "Asia/Kolkata", best first. Empty when it cannot be told from here.
fn system_time_zones() -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(zone) = std::env::var("TZ") {
        let zone = zone.trim_start_matches(':');
        if !zone.is_empty() {
            names.push(zone.to_string());
        }
    }
    #[cfg(unix)]
    if let Ok(target) = std::fs::read_link("/etc/localtime")
        && let Some(name) = target
            .to_str()
            .and_then(|path| path.split("zoneinfo/").nth(1))
        && !name.is_empty()
    {
        names.push(name.to_string());
    }
    names
}

/// The time zone every session uses: the computer's own when the server knows it by
/// that name, otherwise the one the server was set up with.
async fn pick_time_zone(admin: &PgPool) -> anyhow::Result<String> {
    for name in system_time_zones() {
        let known: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
                .bind(&name)
                .fetch_one(admin)
                .await
                .context("look the time zone up")?;
        if known {
            return Ok(name);
        }
    }
    sqlx::query_scalar("SELECT current_setting('log_timezone')")
        .fetch_one(admin)
        .await
        .context("read the server's own time zone")
}

async fn prepare_database(
    postgresql: &PostgreSQL,
    superuser_password: &str,
    person: &str,
) -> anyhow::Result<(String, String, String)> {
    let port = postgresql.settings().port;
    tracing::info!("Preparing the blank database and its roles");

    let core_password = random_password();
    let person_password = random_password();
    let admin = connect_superuser(port, "postgres", superuser_password)
        .await
        .context("connect to local Postgres server as superuser")?;
    let result = async {
        let admin_made =
            prepare_roles_and_database(&admin, &core_password, person, &person_password).await?;
        let time_zone = pick_time_zone(&admin).await?;
        Ok::<_, anyhow::Error>((admin_made, time_zone))
    }
    .await;
    admin.close().await;
    let (admin_made, time_zone) = result?;

    let app_admin = connect_superuser(port, "blank", superuser_password)
        .await
        .context("connect to the blank database as superuser")?;
    let result = prepare_schemas(&app_admin, admin_made).await;
    app_admin.close().await;
    result?;

    tracing::info!("Prepared the blank database and its roles");
    Ok((core_password, person_password, time_zone))
}

async fn connect_superuser(
    port: u16,
    database: &str,
    superuser_password: &str,
) -> Result<PgPool, sqlx::Error> {
    // No statement's text goes to the log: one of them carries a role's password.
    let options = PgConnectOptions::new_without_pgpass()
        .host("127.0.0.1")
        .port(port)
        .username(SUPERUSER)
        .password(superuser_password)
        .database(database)
        .ssl_mode(PgSslMode::Disable)
        .options([("search_path", "pg_catalog")])
        .disable_statement_logging();
    PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
}

async fn connect_role(
    port: u16,
    role: &str,
    password: &str,
    time_zone: &str,
    idle_timeout: Duration,
) -> anyhow::Result<PgPool> {
    // No statement's text goes to the log: a query may hold what a person typed.
    let options = PgConnectOptions::new_without_pgpass()
        .host("127.0.0.1")
        .port(port)
        .username(role)
        .password(password)
        .database("blank")
        .ssl_mode(PgSslMode::Disable)
        .disable_statement_logging();
    let time_zone = time_zone.to_string();
    PgPoolOptions::new()
        .max_connections(4)
        .idle_timeout(idle_timeout)
        .after_connect(move |conn, _meta| {
            let time_zone = time_zone.clone();
            Box::pin(async move {
                sqlx::query("SELECT set_config('TimeZone', $1, false)")
                    .bind(time_zone)
                    .execute(&mut *conn)
                    .await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await
        .with_context(|| format!("connect to the blank database as {role}"))
}

fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn quote_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Checks that a login is a person who may open this workspace, without touching its
/// password, and says why not in the same words at start and when opening another person.
async fn check_person_role(admin: &PgPool, person: &str) -> anyhow::Result<()> {
    let role: Option<(bool, bool, bool)> = sqlx::query_as(
        "SELECT rolsuper, rolcanlogin, \
                (rolvaliduntil IS NOT NULL AND rolvaliduntil < now()) \
         FROM pg_catalog.pg_roles WHERE rolname = $1",
    )
    .bind(person)
    .fetch_optional(admin)
    .await
    .context("look the person up")?;
    let Some((is_super, can_login, expired)) = role else {
        anyhow::bail!("There is no person called {person} in this workspace.");
    };
    if is_super || person == "blank_core" || person == "org" {
        anyhow::bail!("There is no person called {person} in this workspace.");
    }
    if !can_login || expired {
        anyhow::bail!("{person} can no longer open this workspace.");
    }
    Ok(())
}

/// Gives a login a new random password. The superuser's connection runs it.
async fn set_person_password(admin: &PgPool, person: &str, password: &str) -> anyhow::Result<()> {
    sqlx::query(AssertSqlSafe(format!(
        "ALTER ROLE {} WITH PASSWORD {}",
        quote_identifier(person),
        quote_literal(password)
    )))
    .execute(admin)
    .await
    .context("set the person's password")?;
    Ok(())
}

async fn prepare_roles_and_database(
    admin: &PgPool,
    core_password: &str,
    person: &str,
    person_password: &str,
) -> anyhow::Result<bool> {
    let admin_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'admin')")
            .fetch_one(admin)
            .await
            .context("check for the admin role")?;
    sqlx::query(
        "DO $$ BEGIN \
           IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'blank_core') THEN \
             CREATE ROLE blank_core LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION; \
           END IF; \
           IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'org') THEN \
             CREATE ROLE org NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION; \
           END IF; \
         END $$",
    )
    .execute(admin)
    .await
    .context("create the blank_core and org roles")?;

    sqlx::query(AssertSqlSafe(format!(
        "ALTER ROLE blank_core WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD {}",
        quote_literal(core_password)
    )))
    .execute(admin)
    .await
    .context("set the blank_core password")?;
    sqlx::query(
        "ALTER ROLE org WITH NOLOGIN NOSUPERUSER NOCREATEDB CREATEROLE NOREPLICATION BYPASSRLS PASSWORD NULL",
    )
    .execute(admin)
    .await
    .context("close the org role")?;
    sqlx::query("GRANT pg_signal_backend TO org")
        .execute(admin)
        .await
        .context("grant pg_signal_backend to org")?;

    if !admin_exists {
        sqlx::query("CREATE ROLE admin LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION")
            .execute(admin)
            .await
            .context("create the admin role")?;
    }
    sqlx::query("GRANT org TO admin WITH ADMIN TRUE, INHERIT TRUE, SET TRUE")
        .execute(admin)
        .await
        .context("grant org to admin")?;
    sqlx::query("GRANT org TO blank_core WITH INHERIT FALSE, SET TRUE")
        .execute(admin)
        .await
        .context("let blank_core act as org")?;

    check_person_role(admin, person).await?;
    set_person_password(admin, person, person_password).await?;

    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'blank')")
            .fetch_one(admin)
            .await
            .context("check for the blank database")?;
    if !exists {
        sqlx::query("CREATE DATABASE blank OWNER blank_core")
            .execute(admin)
            .await
            .context("create the blank database")?;
    }
    sqlx::query("ALTER DATABASE blank OWNER TO blank_core")
        .execute(admin)
        .await
        .context("set the blank database owner")?;
    sqlx::query("ALTER DATABASE blank SET createrole_self_grant = 'set'")
        .execute(admin)
        .await
        .context("set createrole_self_grant on the blank database")?;
    sqlx::query("ALTER DATABASE blank SET search_path = org")
        .execute(admin)
        .await
        .context("set the blank database search path")?;
    sqlx::query("REVOKE ALL ON DATABASE blank FROM PUBLIC")
        .execute(admin)
        .await
        .context("revoke public rights on the blank database")?;
    sqlx::query("GRANT CONNECT ON DATABASE blank TO PUBLIC")
        .execute(admin)
        .await
        .context("allow everyone to connect to the blank database")?;

    Ok(!admin_exists)
}

async fn prepare_schemas(admin: &PgPool, admin_made: bool) -> anyhow::Result<()> {
    sqlx::query("REVOKE ALL ON SCHEMA public FROM PUBLIC")
        .execute(admin)
        .await
        .context("revoke public rights on schema public")?;
    sqlx::query("CREATE SCHEMA IF NOT EXISTS blank_core AUTHORIZATION blank_core")
        .execute(admin)
        .await
        .context("create schema blank_core")?;
    sqlx::query("ALTER SCHEMA blank_core OWNER TO blank_core")
        .execute(admin)
        .await
        .context("set the blank_core schema owner")?;
    sqlx::query("CREATE SCHEMA IF NOT EXISTS org AUTHORIZATION org")
        .execute(admin)
        .await
        .context("create schema org")?;
    sqlx::query("ALTER SCHEMA org OWNER TO org")
        .execute(admin)
        .await
        .context("set the org schema owner")?;
    sqlx::query("GRANT USAGE ON SCHEMA org TO PUBLIC")
        .execute(admin)
        .await
        .context("allow everyone to use schema org")?;
    sqlx::query("ALTER DEFAULT PRIVILEGES FOR ROLE org REVOKE EXECUTE ON FUNCTIONS FROM PUBLIC")
        .execute(admin)
        .await
        .context("close new org functions to the public")?;
    sqlx::query("ALTER ROLE blank_core IN DATABASE blank SET search_path = blank_core")
        .execute(admin)
        .await
        .context("set the blank_core search path")?;
    sqlx::query("ALTER ROLE org IN DATABASE blank SET search_path = org")
        .execute(admin)
        .await
        .context("set the org search path")?;

    sqlx::query("SET createrole_self_grant = 'set'")
        .execute(admin)
        .await
        .context("let org get roles it makes back")?;
    sqlx::query("SET ROLE org")
        .execute(admin)
        .await
        .context("switch to org to make the ai group")?;
    let made_ai = sqlx::query(
        "DO $$ BEGIN \
           IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'ai') THEN \
             CREATE ROLE ai NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION; \
           END IF; \
         END $$",
    )
    .execute(admin)
    .await
    .context("create the ai group as org");
    sqlx::query("RESET ROLE")
        .execute(admin)
        .await
        .context("switch back from org")?;
    made_ai?;
    sqlx::query("GRANT ai TO admin")
        .execute(admin)
        .await
        .context("put admin in the ai group")?;

    sqlx::query(ENSURE_VIEWS)
        .execute(admin)
        .await
        .context("make org views run with the reader's rights")?;
    if admin_made {
        sqlx::query("REVOKE EXECUTE ON ALL FUNCTIONS IN SCHEMA org FROM PUBLIC")
            .execute(admin)
            .await
            .context("take execute on org functions from the public")?;
    }

    Ok(())
}

mod copy;
pub use copy::{
    COPY_FORMAT, CopyError, CopyFiles, CopyKind, CopyManifest, CopyProgress, CopyStop, CopyUse,
    read_copy_manifest, restore_copy, unpack_copy,
};
