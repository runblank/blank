//! Where the words of each field stand in a flow. A field is known by the name that the rules
//! have for it, such as `name` or `screens.0.parts.1.ask`.

use blank_whatsapp::{Flow, FlowPart};

/// The name of a field of the screen at `screen`.
pub fn of_screen(screen: usize, field: &str) -> String {
    format!("screens.{screen}.{field}")
}

/// The name of a field of one part of a screen.
pub fn of_part(screen: usize, part: usize, field: &str) -> String {
    format!("screens.{screen}.parts.{part}.{field}")
}

/// The name the rules have for the field `at`. They look at the options of a question
/// together, while each is a field of its own.
pub fn in_rules(at: &str) -> &str {
    match at.rsplit_once('.') {
        Some((options, _)) if options.ends_with(".options") => options,
        _ => at,
    }
}

/// Which field of a flow a name means.
enum Spot<'a> {
    Name,
    Screen(usize, &'a str),
    Part(usize, usize, &'a str),
    /// An option of a question.
    Option(usize, usize, usize),
}

fn spot(at: &str) -> Option<Spot<'_>> {
    let pieces: Vec<&str> = at.split('.').collect();
    let number = |piece: &str| piece.parse::<usize>().ok();
    Some(match pieces.as_slice() {
        ["name"] => Spot::Name,
        ["screens", screen, field] => Spot::Screen(number(screen)?, field),
        ["screens", screen, "parts", part, field] => {
            Spot::Part(number(screen)?, number(part)?, field)
        }
        ["screens", screen, "parts", part, "options", place] => {
            Spot::Option(number(screen)?, number(part)?, number(place)?)
        }
        _ => return None,
    })
}

/// The screen a field stands on, and the part it belongs to.
pub fn place_of(at: &str) -> Option<(usize, Option<usize>)> {
    match spot(at)? {
        Spot::Name => None,
        Spot::Screen(screen, _) => Some((screen, None)),
        Spot::Part(screen, part, _) | Spot::Option(screen, part, _) => Some((screen, Some(part))),
    }
}

/// The part a field belongs to.
pub fn part_at<'a>(flow: &'a Flow, at: &str) -> Option<&'a FlowPart> {
    let (screen, part) = place_of(at)?;
    flow.screens.get(screen)?.parts.get(part?)
}

/// What the flow says in the field `at`. `None` when it has no such field now.
pub fn read(flow: &Flow, at: &str) -> Option<String> {
    let words = match spot(at)? {
        Spot::Name => &flow.name,
        Spot::Screen(screen, "title") => &flow.screens.get(screen)?.title,
        Spot::Screen(screen, "button") => &flow.screens.get(screen)?.button,
        Spot::Part(screen, part, field) => {
            let part = flow.screens.get(screen)?.parts.get(part)?;
            match field {
                "ask" => &part.ask,
                "helper" => &part.helper,
                _ => return None,
            }
        }
        Spot::Option(screen, part, place) => {
            let part = flow.screens.get(screen)?.parts.get(part)?;
            part.options.get(place)?
        }
        Spot::Screen(..) => return None,
    };
    Some(words.clone())
}

/// Puts `words` into the field `at`. Does nothing when the flow has no such field now.
pub fn write(flow: &mut Flow, at: &str, words: String) {
    if let Some(field) = field(flow, at) {
        *field = words;
    }
}

fn field<'a>(flow: &'a mut Flow, at: &str) -> Option<&'a mut String> {
    Some(match spot(at)? {
        Spot::Name => &mut flow.name,
        Spot::Screen(screen, "title") => &mut flow.screens.get_mut(screen)?.title,
        Spot::Screen(screen, "button") => &mut flow.screens.get_mut(screen)?.button,
        Spot::Part(screen, part, field) => {
            let part = flow.screens.get_mut(screen)?.parts.get_mut(part)?;
            match field {
                "ask" => &mut part.ask,
                "helper" => &mut part.helper,
                _ => return None,
            }
        }
        Spot::Option(screen, part, place) => {
            let part = flow.screens.get_mut(screen)?.parts.get_mut(part)?;
            part.options.get_mut(place)?
        }
        Spot::Screen(..) => return None,
    })
}

#[cfg(test)]
mod tests {
    use blank_whatsapp::{AnswerKind, FlowPartKind, FlowScreen};

    use super::*;

    #[test]
    fn every_field_is_found_by_its_name() {
        let part = FlowPart {
            kind: FlowPartKind::Dropdown,
            ask: "Time".into(),
            options: vec!["Morning".into(), "Evening".into()],
            helper: String::new(),
            must: true,
            column: None,
            takes: AnswerKind::Text,
            up_to: None,
        };
        let screen = FlowScreen {
            title: "Day".into(),
            button: "Send".into(),
            parts: vec![part],
        };
        let mut flow = Flow {
            name: "Visit".into(),
            screens: vec![screen],
            ..Flow::default()
        };
        let option = of_part(0, 0, "options.1");
        let fields = ["name".to_string(), of_screen(0, "title"), option.clone()];
        for at in fields.iter().chain([&of_part(0, 0, "ask")]) {
            let before = read(&flow, at).unwrap_or_default();
            write(&mut flow, at, format!("{before} 2"));
            assert_eq!(read(&flow, at), Some(format!("{before} 2")), "{at}");
        }
        assert_eq!(read(&flow, &of_part(0, 1, "ask")), None);
        assert_eq!(read(&flow, &of_screen(0, "parts")), None);
        assert_eq!(in_rules(&option), of_part(0, 0, "options"));
        assert_eq!(place_of(&option), Some((0, Some(0))));
    }
}
