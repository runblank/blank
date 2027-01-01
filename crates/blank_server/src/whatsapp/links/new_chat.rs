//! What somebody sees who opens a new chat with a number: questions to tap, and commands to
//! pick after a slash.

use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{ChatCommand, SetNewChat, rules::links::check_new_chat};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::number;
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, nothing_stops},
    meta::MetaError,
    news,
    save_number::{at_meta, change},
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
