//! News that comes in one by one and is taken in together. Meta tells several times of each
//! message that goes out, and with a campaign that is most of what it tells.

use blank_db::WhatsAppEvent;
use blank_whatsapp::events::Change;
use serde_json::Value;

/// How much older one event may be than the next to be taken in with it, in seconds. What is
/// left of them waits as long as the oldest.
const APART: i64 = 60;

/// An event, and the places of others that stand in it too.
pub(super) struct Joined {
    pub(super) event: WhatsAppEvent,
    pub(super) others: Vec<i64>,
}

/// Puts neighbours together that only tell how far messages of the same number got. What could
/// not be kept before stays by itself.
pub(super) fn joined(due: Vec<WhatsAppEvent>) -> Vec<Joined> {
    let mut all: Vec<Joined> = Vec::new();
    for mut event in due {
        let number = of_number(&event.body).map(str::to_string);
        let before = all.last_mut().filter(|before| {
            number.is_some()
                && (before.event.refused, event.refused) == (0, 0)
                && of_number(&before.event.body) == number.as_deref()
                && before.event.age - event.age < APART
        });
        let Some(before) = before else {
            all.push(Joined {
                event,
                others: Vec::new(),
            });
            continue;
        };
        for list in ["contacts", "statuses"] {
            let (of, more) = (value(&mut before.event.body), value(&mut event.body));
            let Value::Array(more) = more[list].take() else {
                continue;
            };
            match &mut of[list] {
                Value::Array(of) => of.extend(more),
                none => *none = Value::Array(more),
            }
        }
        before.others.push(event.place);
    }
    all
}

fn value(event: &mut Value) -> &mut Value {
    &mut event["entry"][0]["changes"][0]["value"]
}

/// The number whose messages an event tells of, when it tells nothing else.
fn of_number(event: &Value) -> Option<&str> {
    const HOLDS: [&str; 4] = ["messaging_product", "metadata", "contacts", "statuses"];
    let changes = Change::all(event)?;
    let [change] = changes.as_slice() else {
        return None;
    };
    let value = change.value().as_object()?;
    let only = value.keys().all(|key| HOLDS.contains(&key.as_str()));
    let only = only && change.field == "messages" && value.get("statuses")?.is_array();
    change.number().filter(|_| only)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn event(place: i64, number: &str, holds: Value) -> WhatsAppEvent {
        let mut value = json!({ "metadata": { "phone_number_id": number } });
        value
            .as_object_mut()
            .unwrap()
            .extend(holds.as_object().unwrap().clone());
        let change = json!({ "field": "messages", "value": value });
        WhatsAppEvent {
            place,
            body: json!({ "entry": [{ "id": "1", "changes": [change] }] }),
            age: 0,
            refused: 0,
        }
    }

    #[test]
    fn only_neighbours_about_the_same_number_are_joined() {
        let status = |id: &str| json!({ "statuses": [{ "id": id }] });
        let all = joined(vec![
            event(1, "a", status("m_1")),
            event(2, "a", status("m_2")),
            event(3, "b", status("m_3")),
            event(4, "b", json!({ "messages": [{ "id": "m_4" }] })),
            event(5, "b", status("m_5")),
        ]);
        let places: Vec<_> = all
            .iter()
            .map(|one| (one.event.place, one.others.clone()))
            .collect();
        assert_eq!(
            places,
            [(1, vec![2]), (3, vec![]), (4, vec![]), (5, vec![])]
        );
        let mut first = all.into_iter().next().unwrap().event.body;
        assert_eq!(
            value(&mut first)["statuses"],
            json!([{ "id": "m_1" }, { "id": "m_2" }])
        );
    }
}
