//! What the rules look for in words: variables, emojis, formatting, and questions for numbers
//! that Meta doesn't let a business ask for.

use crate::Refusal;

/// The names between double brackets, each once, in the order they stand in.
pub fn variables(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (_, name) in brackets(text) {
        if is_word(name) && !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// A variable as it is written in a text.
pub fn written(name: &str) -> String {
    format!("{{{{{name}}}}}")
}

/// Everything in double brackets, whether it is a variable or not, and where it starts.
pub fn brackets(text: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("{{").map(|start| start + from) {
        let inside = &text[start + 2..];
        let end = inside.find(['{', '}']).unwrap_or(inside.len());
        if inside[end..].starts_with("}}") {
            found.push((start, &inside[..end]));
            from = start + 2 + end + 2;
        } else {
            from = start + 1;
        }
    }
    found
}

/// The text with something else in place of each pair of double brackets.
pub fn replace_brackets(text: &str, mut with: impl FnMut(&str) -> String) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut from = 0;
    for (start, name) in brackets(text) {
        replaced.push_str(&text[from..start]);
        replaced.push_str(&with(name));
        from = start + name.len() + 4;
    }
    replaced.push_str(&text[from..]);
    replaced
}

/// Letters, numbers and underscores only, and at least one.
pub fn is_word(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(is_word_byte)
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// How long a text is, as Meta and the counters on the screens count it.
pub fn length(text: &str) -> usize {
    text.chars().count()
}

/// A number with a comma between the thousands.
pub fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut written = String::new();
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(3) {
            written.push(',');
        }
        written.push(digit);
    }
    written
}

/// What is wrong when a text is longer than Meta takes.
pub fn too_long(field: &str, text: &str, most: usize) -> Option<Refusal> {
    (length(text) > most).then(|| {
        Refusal::at(
            field,
            format!("Up to {} characters.", thousands(most as u64)),
        )
    })
}

/// Which of these texts is the same as an earlier one, whatever the size of its letters.
pub fn repeated<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
    let mut seen: Vec<String> = Vec::new();
    let mut again = Vec::new();
    for (place, text) in texts.into_iter().enumerate() {
        let text = text.trim().to_lowercase();
        if !text.is_empty() && seen.contains(&text) {
            again.push(place);
        }
        seen.push(text);
    }
    again
}

/// Bold, italic and the other marks WhatsApp turns into formatting.
pub fn has_formatting(text: &str) -> bool {
    let edge = |letter: Option<char>| letter.is_none_or(char::is_whitespace);
    let letters: Vec<char> = text.chars().collect();
    letters
        .iter()
        .enumerate()
        .any(|(place, letter)| match letter {
            '*' | '~' | '`' => true,
            '_' => {
                edge(place.checked_sub(1).map(|before| letters[before]))
                    || edge(letters.get(place + 1).copied())
            }
            _ => false,
        })
}

pub const ASKS_FOR_NUMBERS: &str =
    "Meta rejects messages that ask for a full card, bank account or ID number.";

/// Whether a text asks for a whole card, account or ID number, or for papers that show one.
/// The last four digits are allowed. It goes by words only, so it may warn but never stop.
pub fn asks_for_numbers(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let allowed = ["last 4", "last four", "ending in", "ending with"];
    if allowed.iter().any(|words| text.contains(words)) {
        return false;
    }
    let bytes = text.as_bytes();
    (0..bytes.len())
        .filter(|&at| is_word_byte(bytes[at]) && (at == 0 || !is_word_byte(bytes[at - 1])))
        .any(|at| {
            let here = &text[at..];
            NUMBER_WORDS.iter().any(|words| here.starts_with(words))
                || WHOLE_NUMBER_WORDS.iter().any(|words| {
                    here.strip_prefix(words)
                        .is_some_and(|rest| !rest.bytes().next().is_some_and(is_word_byte))
                })
        })
}

/// What such a question starts with, whatever follows.
const NUMBER_WORDS: [&str; 4] = [
    "card number",
    "card details",
    "account number",
    "pan number",
];

/// The same, where the last word has to end there.
const WHOLE_NUMBER_WORDS: [&str; 25] = [
    "card no",
    "account no",
    "pan no",
    "pan card",
    "cvv",
    "bank statement",
    "bank statements",
    "iban",
    "aadhar",
    "aadhaar",
    "passport",
    "social security",
    "ssn",
    "national id",
    "tax id",
    "government id",
    "photo id",
    "voter id",
    "id proof",
    "id card",
    "id cards",
    "id number",
    "id numbers",
    "driving licence",
    "driving license",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_are_told_from_the_last_four_digits() {
        for asks in [
            "Reply with your bank account number.",
            "Send us your card number and CVV.",
            "Please share your Aadhaar.",
            "Send a photo of your passport.",
            "Your PAN card is needed.",
            "Send your national ID.",
            "Share your ID proof",
            "Send your IBAN",
        ] {
            assert!(asks_for_numbers(asks), "{asks}");
        }
        for fine in [
            "Your card ending in 4242 was charged.",
            "Share the last 4 digits of your card number.",
            "Your account is ready.",
            "Your order number is 10421.",
            "Pick a card for the gift.",
            "The kitchen panel is ready.",
            "Your ID is not needed.",
            "We accept cards and cash.",
        ] {
            assert!(!asks_for_numbers(fine), "{fine}");
        }
    }

    #[test]
    fn brackets_are_found_and_replaced() {
        assert_eq!(variables("{{1}} {{{2}}} {{a b}} {{1}} {3}"), ["1", "2"]);
        assert_eq!(
            replace_brackets("a {{1}}{{b#}} c", |name| name.len().to_string()),
            "a 12 c"
        );
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
