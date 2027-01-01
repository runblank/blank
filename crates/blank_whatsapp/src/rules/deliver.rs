//! An address in India, read out of one line.

use crate::DeliverTo;

/// The states and territories of India, as Meta wants to hear them.
const STATES: [&str; 36] = [
    "Andaman and Nicobar Islands",
    "Andhra Pradesh",
    "Arunachal Pradesh",
    "Assam",
    "Bihar",
    "Chandigarh",
    "Chhattisgarh",
    "Dadra and Nagar Haveli and Daman and Diu",
    "Delhi",
    "Goa",
    "Gujarat",
    "Haryana",
    "Himachal Pradesh",
    "Jammu and Kashmir",
    "Jharkhand",
    "Karnataka",
    "Kerala",
    "Ladakh",
    "Lakshadweep",
    "Madhya Pradesh",
    "Maharashtra",
    "Manipur",
    "Meghalaya",
    "Mizoram",
    "Nagaland",
    "Odisha",
    "Puducherry",
    "Punjab",
    "Rajasthan",
    "Sikkim",
    "Tamil Nadu",
    "Telangana",
    "Tripura",
    "Uttar Pradesh",
    "Uttarakhand",
    "West Bengal",
];

impl DeliverTo {
    /// Reads an address such as `14 Lake View Road, Bengaluru, Karnataka 560042` for somebody
    /// with this name. What isn't found stays empty.
    pub fn of_line(line: &str, name: &str) -> DeliverTo {
        let (pin, rest) = take_pin(line);
        let trims = |letter: char| letter.is_whitespace() || "-.:".contains(letter);
        let parts = rest.split([',', '\n']).map(|part| part.trim_matches(trims));
        let same = |one: &str, other: &str| one.to_lowercase() == other.to_lowercase();
        let parts = parts.filter(|part| !part.is_empty() && !same(part, "India"));
        let mut parts: Vec<String> = parts.map(str::to_string).collect();
        if parts.len() > 1 && same(&parts[0], name.trim()) {
            parts.remove(0);
        }
        let state = parts.last().and_then(|last| take_state(last));
        let state = state.map(|(state, before)| {
            parts.pop();
            // The city can stand before it without a comma.
            parts.extend((!before.is_empty()).then_some(before));
            state.to_string()
        });
        let city = state.as_ref().and_then(|state| match parts.len() {
            // Delhi is a city too.
            0 | 1 => ["Delhi", "Chandigarh"]
                .contains(&state.as_str())
                .then(|| state.clone()),
            _ => parts.pop(),
        });
        DeliverTo {
            name: name.trim().to_string(),
            address: parts.join(", "),
            city: city.unwrap_or_default(),
            state: state.unwrap_or_default(),
            pin: pin.unwrap_or_default(),
        }
    }
}

/// The last six digits in a row, with at most one space in their middle, and the line without
/// them. A longer number is no pin code.
fn take_pin(line: &str) -> (Option<String>, String) {
    let letters: Vec<char> = line.chars().collect();
    let digit = |place: usize| letters.get(place).is_some_and(char::is_ascii_digit);
    let alone = |from: usize, to: usize| !(from > 0 && digit(from - 1)) && !digit(to);
    for from in (0..letters.len()).rev() {
        for space in [false, true] {
            let to = from + 6 + usize::from(space);
            let fits = |place: usize| match space && place == from + 3 {
                true => letters.get(place) == Some(&' '),
                false => digit(place),
            };
            if (from..to).all(fits) && alone(from, to) {
                let pin = letters[from..to].iter().filter(|letter| **letter != ' ');
                let rest = letters[..from].iter().chain(&letters[to..]);
                return (Some(pin.collect()), rest.collect());
            }
        }
    }
    (None, line.to_string())
}

/// The state at the end of a text, and what stands before it.
fn take_state(text: &str) -> Option<(&'static str, String)> {
    let text = text.to_string();
    STATES.iter().find_map(|state| {
        let begins = text.len().checked_sub(state.len())?;
        let (before, end) = text.split_at_checked(begins)?;
        let whole = before.is_empty() || before.ends_with(char::is_whitespace);
        (whole && end.eq_ignore_ascii_case(state)).then(|| (*state, before.trim().to_string()))
    })
}
