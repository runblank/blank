//! Where the words of each field stand in a flow. A field is known by the name that the rules
//! have for it, such as `name` or `screens.0.parts.1.ask`.

use blank_whatsapp::Flow;

/// The name of a field of the screen at `screen`.
pub fn of_screen(screen: usize, field: &str) -> String {
    format!("screens.{screen}.{field}")
}

/// The name of a field of one part of a screen.
pub fn of_part(screen: usize, part: usize, field: &str) -> String {
    format!("screens.{screen}.parts.{part}.{field}")
}

/// Which field of a flow a name means.
enum Spot<'a> {
    Name,
    Screen(usize, &'a str),
    Part(usize, usize, &'a str),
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
        _ => return None,
    })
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
        Spot::Screen(..) => return None,
    })
}
