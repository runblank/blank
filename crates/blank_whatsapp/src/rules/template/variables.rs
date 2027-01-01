//! The variables of a template: how they are written, where they stand, and their samples.

use std::collections::BTreeMap;

use crate::{
    Fix, Refusal, VariableKind,
    rules::text::{brackets, is_word, replace_brackets, variables, written},
};

/// How many variables a text has, each time it stands there.
pub fn count(text: &str) -> usize {
    brackets(text)
        .iter()
        .filter(|(_, name)| is_word(name))
        .count()
}

/// The text without its variables.
pub fn without(text: &str) -> String {
    replace_brackets(text, |name| match is_word(name) {
        true => String::new(),
        false => written(name),
    })
}

/// How many words a text has beside its variables.
pub fn words(text: &str) -> usize {
    replace_brackets(text, |name| match is_word(name) {
        true => " ".to_string(),
        false => written(name),
    })
    .split_whitespace()
    .filter(|word| word.contains(char::is_alphanumeric))
    .count()
}

/// Where the variables of a message stand, when its formatting and spaces don't count.
pub struct Core {
    pub starts_at_variable: bool,
    pub ends_at_variable: bool,
    /// Two variables with no word between them, not even a space.
    pub side_by_side: bool,
}

pub fn core(body: &str) -> Core {
    // A variable becomes one letter that nobody can type into a message.
    const VARIABLE: char = '\0';
    let marked = replace_brackets(body, |name| match is_word(name) {
        true => VARIABLE.to_string(),
        false => written(name),
    });
    let is_mark = |letter: &char| matches!(letter, '*' | '_' | '~' | '`');
    let unmarked: String = marked.chars().filter(|letter| !is_mark(letter)).collect();
    let bare = unmarked.trim();
    Core {
        starts_at_variable: bare.starts_with(VARIABLE),
        ends_at_variable: bare.ends_with(VARIABLE),
        side_by_side: unmarked.contains("\0\0"),
    }
}

/// Checks how the variables are written. Says whether they all are as they should be.
pub fn check(at: &str, text: &str, kind: VariableKind, wrong: &mut Vec<Refusal>) -> bool {
    let named = kind == VariableKind::Name;
    let found = brackets(text);
    let mut fine = true;
    if let Some((_, name)) = found.iter().find(|(_, name)| !is_written_as(name, kind)) {
        let variable = written(name);
        let number = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit());
        wrong.push(Refusal::at(
            at,
            if named && number {
                format!("{variable} is a number. Use a name, or set Type of variable to Number.")
            } else if named {
                format!(
                    "{variable} can only have lowercase letters and underscores, like \
                     {{{{first_name}}}}."
                )
            } else if is_word(name) {
                format!("{variable} is a name. Use a number, or set Type of variable to Name.")
            } else {
                format!("{variable} isn't a variable. Write it like {{{{1}}}}.")
            },
        ));
        fine = false;
    }
    let rest = replace_brackets(text, |_| String::new());
    if rest.contains("{{") || rest.contains("}}") || has_single_brackets(&rest) {
        let like = written(if named { "first_name" } else { "1" });
        wrong.push(Refusal::at(
            at,
            format!("A variable needs two brackets on each side, like {like}."),
        ));
        fine = false;
    }
    if fine && named {
        let twice = found
            .iter()
            .enumerate()
            .find(|(place, (_, name))| found[..*place].iter().any(|(_, known)| known == name));
        if let Some((_, (_, name))) = twice {
            wrong.push(Refusal::at(
                at,
                format!("{} is used twice. Use each name only once.", written(name)),
            ));
        }
    } else if fine {
        let names = variables(text);
        let in_order = |(place, name): (usize, &String)| *name == (place + 1).to_string();
        if !names.iter().enumerate().all(in_order) {
            let order: Vec<String> = (1..=names.len())
                .map(|number| written(&number.to_string()))
                .collect();
            wrong.push(
                Refusal::at(
                    at,
                    format!("Number the variables in order: {}.", order.join(", ")),
                )
                .fix(Fix::Renumber),
            );
        }
    }
    fine
}

/// Checks that every variable has a sample.
pub fn check_samples(
    at: &str,
    text: &str,
    samples: &BTreeMap<String, String>,
    wrong: &mut Vec<Refusal>,
) {
    for name in variables(text) {
        if samples
            .get(&name)
            .is_none_or(|sample| sample.trim().is_empty())
        {
            wrong.push(Refusal::empty(format!("{at}.{name}"), "Enter a sample."));
        }
    }
}

fn is_written_as(name: &str, kind: VariableKind) -> bool {
    !name.is_empty()
        && match kind {
            VariableKind::Name => name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_'),
            VariableKind::Number => {
                !name.starts_with('0') && name.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
}

/// A word in single brackets, which was probably meant as a variable.
fn has_single_brackets(text: &str) -> bool {
    text.split('{').skip(1).any(|after| {
        after
            .split_once('}')
            .is_some_and(|(inside, _)| is_word(inside))
    })
}
