//! What somebody sees who opens a new chat with a number: questions to tap, and commands to
//! pick after a slash.

use std::sync::Arc;

use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{ChatCommand, SetNewChat, rules::links::check_new_chat};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::number;
use crate::{
    shared::Shared,
    whatsapp::{
        functions::{Answer, Came, Step, Work, broke, nothing_stops},
        meta::{Meta, MetaError},
        news,
        save_number::{at_meta, change},
    },
};

/// What Meta calls both together.
const AT_META: &str = "conversational_automation";

pub(in crate::whatsapp) async fn set_new_chat(
    work: &Work,
    with: SetNewChat,
    step: Step,
) -> Answer<SetNewChat> {
    let number = number(work, &with.number).await?;
    let question = |asks: String| asks.trim().to_string();
    let command = |command: ChatCommand| ChatCommand {
        name: command.name.trim().trim_start_matches('/').to_string(),
        does: command.does.trim().to_string(),
    };
    // A line that was left empty isn't there.
    let with = SetNewChat {
        questions: with.questions.map(|questions| {
            let questions = questions.into_iter().map(question);
            questions.filter(|asks| !asks.is_empty()).collect()
        }),
        commands: with.commands.map(|commands| {
            let commands = commands.into_iter().map(command);
            commands
                .filter(|command| !(command.name.is_empty() && command.does.is_empty()))
                .collect()
        }),
        ..with
    };
    let warned = nothing_stops(check_new_chat(&with))?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    let new = with.clone();
    let row = change(work, &number.name, move |row| {
        keep(&mut row.new_chat, new.questions, new.commands);
    });
    let row = row.await?;
    if let Err(no) = tell(work, &number, &with).await {
        let before = number.new_chat;
        let back = work.db.change_whatsapp_row::<WhatsAppNumber>(
            WhatsAppBy::Blank,
            &[&number.name],
            move |row| row.new_chat = before,
        );
        back.await.map_err(broke)?;
        return Err(vec![no.refusal()]);
    }
    news::changed(&work.shared, &[Part::Number], None);
    Ok((Came::Done(stands(&row)), warned))
}

/// Gives Meta what is new.
async fn tell(work: &Work, number: &WhatsAppNumber, new: &SetNewChat) -> Result<(), MetaError> {
    let mut with = Map::new();
    if let Some(questions) = &new.questions {
        with.insert("prompts".to_string(), json!(questions));
    }
    if let Some(commands) = &new.commands {
        let commands = commands.iter().map(
            |command| json!({ "command_name": command.name, "command_description": command.does }),
        );
        with.insert("commands".to_string(), commands.collect());
    }
    if with.is_empty() {
        return Ok(());
    }
    let (meta, id) = at_meta(work, number)?;
    let path = format!("{id}/{AT_META}");
    meta.ask(Method::POST, &path, &with.into()).await.map(drop)
}

/// Puts what is new into what a number keeps.
fn keep(
    kept: &mut Map<String, Value>,
    questions: Option<Vec<String>>,
    commands: Option<Vec<ChatCommand>>,
) {
    if let Some(questions) = questions {
        kept.insert("questions".to_string(), json!(questions));
    }
    if let Some(commands) = commands {
        kept.insert("commands".to_string(), json!(commands));
    }
}

fn stands(number: &WhatsAppNumber) -> SetNewChat {
    SetNewChat {
        number: number.name.clone(),
        questions: part(&number.new_chat, "questions"),
        commands: part(&number.new_chat, "commands"),
    }
}

fn part<T: DeserializeOwned>(kept: &Map<String, Value>, name: &str) -> Option<T> {
    serde_json::from_value(kept.get(name)?.clone()).ok()
}

/// Reads at Meta what a new chat with a number shows, and keeps it.
pub(in crate::whatsapp) async fn look(shared: &Arc<Shared>, number: &WhatsAppNumber) {
    match read(shared, number).await {
        Ok(true) => news::changed(shared, &[Part::Number], None),
        Ok(false) => {}
        Err(error) => {
            shared
                .whatsapp
                .missed("what a new chat shows was not read", &error);
        }
    }
}

/// Gives whether it is something else than before.
async fn read(shared: &Shared, number: &WhatsAppNumber) -> anyhow::Result<bool> {
    let (Some(account), Some(id), Some(db)) =
        (&number.account_id, &number.meta_id, shared.database())
    else {
        return Ok(false);
    };
    let no = |_: MetaError| anyhow::anyhow!("Meta did not say what it is");
    let meta = Meta::of(shared, account).map_err(no)?;
    let fields = json!({ "fields": AT_META });
    let said = meta.ask(Method::GET, id, &fields).await.map_err(no)?;
    let said = &said[AT_META];
    let questions = said["prompts"].as_array().into_iter().flatten();
    let questions = questions.filter_map(|asks| asks.as_str().map(str::to_string));
    let commands = said["commands"].as_array().into_iter().flatten();
    let commands = commands.filter_map(|command| {
        Some(ChatCommand {
            name: command["command_name"].as_str()?.to_string(),
            does: command["command_description"].as_str()?.to_string(),
        })
    });
    let mut now = number.new_chat.clone();
    keep(
        &mut now,
        Some(questions.collect()),
        Some(commands.collect()),
    );
    if now == number.new_chat {
        return Ok(false);
    }
    let keep = move |row: &mut WhatsAppNumber| row.new_chat = now;
    let kept = db.change_whatsapp_row(WhatsAppBy::Blank, &[&number.name], keep);
    Ok(kept.await?.is_some())
}
