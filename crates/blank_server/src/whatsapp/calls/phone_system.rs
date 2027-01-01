//! Handing the calls of a number to the company's own phone system, and bringing them back.
//! Meta makes the password for it. Blank shows it and keeps it nowhere.

use std::{net::Ipv4Addr, time::Duration};

use blank_db::{Stored, WhatsAppNumber};
use blank_protocol::whatsapp::{Part, PhoneSystem};
use blank_whatsapp::{
    Clock, PhoneSystemStands, Refusal, SetPhoneSystem, refusals::chats::no_phone_system,
    rules::numbers::is_phone_system,
};
use reqwest::{Client, Method, redirect::Policy};
use serde_json::{Map, Value, json};

use super::{
    at_meta::on_or_off,
    moment,
    set::{back, tell, usable},
    settings::{can_call, known},
};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work},
    links, news,
    save_number::{at_meta, change},
};

/// The port a phone system mostly has for TLS.
const PORT: u32 = 5061;

/// How long it has to answer.
const ANSWERS_IN: Duration = Duration::from_secs(6);

pub(in crate::whatsapp) async fn set_phone_system(
    work: &Work,
    with: SetPhoneSystem,
    step: Step,
) -> Answer<SetPhoneSystem> {
    let _alone = work.shared.whatsapp.calls.setting.lock().await;
    let number = links::number(work, &with.number).await?;
    let clock = Clock::of(Some(work.db.time_zone()));
    usable(&number, &clock)?;
    let settings = known(&number, &clock, moment());
    let system = phone_system(&with).await.map_err(|why| vec![why])?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), Vec::new()));
    }

    if system != settings.phone_system {
        let new = system.clone();
        let keep = move |row: &mut WhatsAppNumber| {
            row.phone_system = new.map(|new| match json!(new) {
                Value::Object(new) => Stored(new),
                _ => Stored::default(),
            });
            row.can_call = can_call(row, &settings);
        };
        change(work, &number.name, keep).await?;
        if let Err(no) = tell(work, &number, for_meta(system.as_ref())).await {
            back(work, number).await?;
            return Err(no);
        }
        news::changed(&work.shared, &[Part::Standing, Part::Number], None);
    }
    let password = match system {
        Some(_) => password(work, &number).await,
        None => None,
    };
    let stands = PhoneSystemStands {
        connected: system.is_some(),
        password,
    };
    Ok((Came::Done(stands), Vec::new()))
}

/// The server somebody gave, once it has answered. Nothing when the calls come back.
async fn phone_system(with: &SetPhoneSystem) -> Result<Option<PhoneSystem>, Refusal> {
    let server = with.server.as_deref().unwrap_or_default().trim();
    let server = ["sips:", "sip:", "https://"]
        .into_iter()
        .find_map(|before| server.strip_prefix(before))
        .unwrap_or(server)
        .to_lowercase();
    if server.is_empty() {
        return Ok(None);
    }
    let asked = SetPhoneSystem {
        port: with.port.or(Some(PORT)),
        server: Some(server.clone()),
        ..with.clone()
    };
    let port = asked.port.unwrap_or(PORT);
    // Meta only takes a name, never the numbers of an address.
    let named = is_phone_system(&asked) && server.parse::<Ipv4Addr>().is_err();
    match u16::try_from(port) {
        Ok(port) if named && answers(&server, port).await => Ok(Some(PhoneSystem { server, port })),
        _ => Err(no_phone_system(&server, port)),
    }
}

/// Whether something speaks TLS there, with a certificate that is good for its name. What it
/// says after that doesn't matter: a phone system doesn't understand what it is asked here.
async fn answers(server: &str, port: u16) -> bool {
    let asking = Client::builder()
        .connect_timeout(ANSWERS_IN)
        .timeout(ANSWERS_IN + Duration::from_secs(1))
        .redirect(Policy::none())
        .no_proxy()
        .http1_only()
        .build();
    let Ok(asking) = asking else {
        return false;
    };
    let asked = asking.head(format!("https://{server}:{port}/")).send();
    asked
        .await
        .map_or_else(|error| !error.is_connect(), |_| true)
}

/// The phone system as Meta takes it. It also tells Blank how the calls went, so that each is
/// still in the list.
fn for_meta(system: Option<&PhoneSystem>) -> Map<String, Value> {
    let mut sip = json!({
        "status": on_or_off(system.is_some()),
        "webhook_delivery": "ENABLED",
    });
    if let Some(system) = system {
        sip["servers"] = json!([{ "hostname": system.server, "port": system.port }]);
    }
    Map::from_iter([("sip".to_string(), sip)])
}

/// The password Meta made for the phone system.
async fn password(work: &Work, number: &WhatsAppNumber) -> Option<String> {
    let (meta, id) = at_meta(work, number).ok()?;
    let with = json!({ "include_sip_credentials": "true" });
    let path = format!("{id}/settings");
    let said = meta.ask(Method::GET, &path, &with).await.ok()?;
    let password = said["calling"]["sip"]["servers"][0]["sip_user_password"].as_str();
    password.map(str::to_string)
}
