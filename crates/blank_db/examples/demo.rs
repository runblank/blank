use blank_db::{Database, DbConfig, FactOutcome, MigrationProposal, NewFact, Outcome};
use std::path::PathBuf;

const RULE_CARD: &str = r#"{"name": "New rule", "meta": "You described it", "plan": "Take a 40% deposit on jobs over $15,000. Tested on a sample job: $18,000 total, $7,200 deposit.", "done": "Jobs over $15,000 now take a 40% deposit.", "source": "You typed", "quote": [{"text": "“For ", "marked": false}, {"text": "jobs over 15k", "marked": true}, {"text": ", take a ", "marked": false}, {"text": "40% deposit", "marked": true}, {"text": " before we start.”", "marked": false}], "facts": [{"label": "Applies to", "value": "All jobs"}, {"label": "Over", "value": "$15,000"}, {"label": "Deposit", "value": "40%"}]}"#;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 1 {
        println!("usage: demo <new folder>");
        std::process::exit(2);
    }
    let folder = PathBuf::from(&args[0]);
    if folder.exists() {
        match std::fs::read_dir(&folder) {
            Ok(mut entries) => {
                if entries.next().is_some() {
                    println!(
                        "FAIL {} already holds something. Give a folder that does not exist yet.",
                        folder.display()
                    );
                    std::process::exit(1);
                }
            }
            Err(error) => {
                println!("FAIL read {}: {error:#}", folder.display());
                std::process::exit(1);
            }
        }
    }
    if let Err(error) = run(folder.clone()) {
        println!("FAIL {error:#}");
        std::process::exit(1);
    }
    println!("Sample workspace is ready in {}", folder.display());
}

fn run(folder: PathBuf) -> anyhow::Result<()> {
    let install_dir = DbConfig::for_app("dev.blank.app")?.install_dir;
    let db = Database::start(DbConfig {
        install_dir,
        state_dir: folder,
        person: None,
        on_machine: false,
        preview: false,
    })?;

    let work = db.block_on(async {
        let migration = match db
            .propose_migration(
                "ai",
                "Set up leads, jobs, invoices and materials",
                include_str!("demo/workspace.sql"),
                include_str!("demo/undo.sql"),
            )
            .await?
        {
            MigrationProposal::Recorded(migration) => migration,
            MigrationProposal::Refused(report) => anyhow::bail!(
                "{}",
                report
                    .problem()
                    .unwrap_or_else(|| "the structure was refused".to_string())
            ),
        };
        let changes = migration.preview.changes.len();
        match db.apply_migration(migration.id, "owner").await? {
            Outcome::Done => {}
            Outcome::Failed(reason) => anyhow::bail!("{reason}"),
        }
        println!("Structure: applied, {changes} changes");

        sqlx::raw_sql(include_str!("demo/rows.sql"))
            .execute(db.org())
            .await?;
        println!("Rows: loaded");

        let (jan_1, tomorrow, today_words): (String, String, String) = sqlx::query_as(
            "SELECT make_date(date_part('year', current_date)::int + 1, 1, 1)::text, (current_date + 1)::text, to_char(current_date, 'Mon FMDD')",
        )
        .fetch_one(db.core())
        .await?;

        let payment_id = record_and_handle(
            &db,
            "payment_received",
            "Bayside Freight",
            r#"{"customer": "Bayside Freight", "invoice": 1038, "amount": 6100}"#.to_string(),
            "Bank notice",
            r#"[{"text": "Incoming transfer from Bayside Freight, ", "marked": false}, {"text": "$6,100.00", "marked": true}, {"text": ", reference ", "marked": false}, {"text": "INV 1038", "marked": true}]"#.to_string(),
        )
        .await?;
        record_and_handle(
            &db,
            "payment_received",
            "Kestrel Foods",
            r#"{"customer": "Kestrel Foods", "invoice": 1039, "amount": 1450}"#.to_string(),
            "Bank notice",
            r#"[{"text": "Incoming transfer from Kestrel Foods, ", "marked": false}, {"text": "$1,450.00", "marked": true}, {"text": ", reference ", "marked": false}, {"text": "INV 1039", "marked": true}]"#.to_string(),
        )
        .await?;
        let rule = match db
            .propose_migration(
                "ai",
                "Take a 40% deposit on jobs over $15,000",
                include_str!("demo/rule.sql"),
                include_str!("demo/rule_undo.sql"),
            )
            .await?
        {
            MigrationProposal::Recorded(migration) => migration,
            MigrationProposal::Refused(report) => anyhow::bail!(
                "{}",
                report
                    .problem()
                    .unwrap_or_else(|| "the rule was refused".to_string())
            ),
        };
        db.add_rule("ai", rule.id, RULE_CARD).await?;
        record_and_handle(
            &db,
            "invoices_due",
            "14 routine invoices",
            "{}".to_string(),
            "",
            "[]".to_string(),
        )
        .await?;
        record_and_handle(
            &db,
            "payment_promised",
            "Northstar Co.",
            format!(r#"{{"customer": "Northstar Co.", "invoice": 1041, "until": "{tomorrow}", "note": "Mike said their accounts payable run clears on {today_words}."}}"#),
            "Call note",
            format!(r#"[{{"text": "“Our AP run clears {today_words}. Please ", "marked": false}}, {{"text": "don’t resend the invoice before then", "marked": true}}, {{"text": ".”", "marked": false}}]"#),
        )
        .await?;
        record_and_handle(
            &db,
            "deposit_received",
            "Harbor Plumbing",
            r#"{"customer": "Harbor Plumbing", "amount": 2000, "job": "Q1 pipe inspection", "owner": "Dev"}"#.to_string(),
            "Note you typed",
            r#"[{"text": "“Harbor ", "marked": false}, {"text": "wired half today, $2,000", "marked": true}, {"text": ". Get them on ", "marked": false}, {"text": "Dev’s schedule", "marked": true}, {"text": ".”", "marked": false}]"#.to_string(),
        )
        .await?;
        record_and_handle(
            &db,
            "quote_signed",
            "Crestline Roof",
            format!(r#"{{"customer": "Crestline Roof", "title": "Roof replacement", "starts_on": "{jan_1}", "owner": "Sarah", "amount": 6500, "promised": ["Gutters included", "No Friday visits"]}}"#),
            "Email from Tom at Crestline Roof",
            r#"[{"text": "“Looks good, signed. Let’s ", "marked": false}, {"text": "start Jan 1", "marked": true}, {"text": ". Make sure ", "marked": false}, {"text": "gutters are included", "marked": true}, {"text": " and ", "marked": false}, {"text": "avoid Fridays", "marked": true}, {"text": ".”", "marked": false}]"#.to_string(),
        )
        .await?;

        match db.approve_proposal(payment_id, "owner").await?.outcome {
            Outcome::Done => {}
            Outcome::Failed(reason) => anyhow::bail!("{reason}"),
        }

        let lists = db.lists().await?;
        let line = lists
            .iter()
            .map(|list| {
                let count = list
                    .count
                    .map(|count| count.to_string())
                    .unwrap_or_else(|| "?".to_string());
                if list.scopes.is_empty() {
                    format!("{} {count}", list.name)
                } else {
                    let scopes = list
                        .scopes
                        .iter()
                        .map(|scope| format!("{} {}", scope.name, scope.count))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{} {count} ({scopes})", list.name)
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        println!("Lists: {line}");

        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT status, coalesce(card->>'name', ''), coalesce(card->>'amount', '') FROM blank_core.proposals ORDER BY (status = 'approved'), id DESC",
        )
        .fetch_all(db.core())
        .await?;
        println!("Today:");
        for (status, name, amount) in rows {
            println!("  {status:<9} {name:<20} {amount}");
        }
        let today = db.today().await?;
        let Some(about) = today.iter().find_map(|item| item.about.clone()) else {
            anyhow::bail!("no row on Today says what it is about");
        };
        let Some(sheet) = db.sheet(about.kind.clone(), about.key.clone()).await? else {
            anyhow::bail!("no sheet for {} {}", about.kind, about.key);
        };
        let linked: usize = sheet.groups.iter().map(|group| group.rows.len()).sum();
        println!(
            "Sheet: {} ({}), {} fields, {} linked, {} remembered",
            sheet.title,
            sheet.sub,
            sheet.fields.len(),
            linked,
            sheet.memory.len()
        );
        Ok::<_, anyhow::Error>(())
    });

    match work {
        Ok(()) => db.stop(),
        Err(error) => {
            let _ = db.stop();
            Err(error)
        }
    }
}

async fn record_and_handle(
    db: &Database,
    kind: &str,
    customer: &str,
    data: String,
    source: &str,
    quote: String,
) -> anyhow::Result<i64> {
    let fact = db
        .record_fact(
            "ai",
            NewFact {
                kind: kind.to_string(),
                data,
                source: source.to_string(),
                quote,
            },
        )
        .await?;
    match db.handle_fact(fact.id, "ai").await? {
        FactOutcome::Prepared(ids) if ids.len() == 1 => Ok(ids[0]),
        FactOutcome::Prepared(ids) => anyhow::bail!(
            "{kind} for {customer} prepared {} proposals, expected one",
            ids.len()
        ),
        FactOutcome::NoHandler => {
            anyhow::bail!("{kind} for {customer} had no handler")
        }
        FactOutcome::Failed(reason) => {
            anyhow::bail!("{kind} for {customer} failed: {reason}")
        }
    }
}
