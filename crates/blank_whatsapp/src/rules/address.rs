//! Web addresses, phone numbers and email addresses.

use std::ops::Range;

/// The most characters Meta takes in a web address.
pub const LONGEST_ADDRESS: usize = 2000;

pub const ENTER_ADDRESS: &str = "Enter the website address.";
pub const NEEDS_SCHEME: &str = "The address must start with https:// or http://.";
pub const FULL_ADDRESS: &str = "Enter the full address, starting with https://.";
pub const ENTER_PHONE: &str = "Enter the phone number.";
pub const WITH_COUNTRY_CODE: &str = "Enter the number with its country code, like +91 90000 12345.";
pub const NOT_AN_EMAIL: &str = "That doesn't look like an email address.";

/// What is wrong with the address behind a template's button.
pub fn wrong_button_address(address: &str) -> Option<&'static str> {
    let address = address.trim();
    if address.is_empty() {
        Some(ENTER_ADDRESS)
    } else if after_scheme(address).is_none() {
        Some(NEEDS_SCHEME)
    } else if address.contains(char::is_whitespace) {
        Some("The address can't have spaces.")
    } else if !is_full_address(address) {
        Some("This isn't a full web address.")
    } else if leads_to_whatsapp(address) {
        Some("Meta doesn't allow WhatsApp links on a button.")
    } else {
        None
    }
}

/// Whether it starts with https:// or http:// and names a whole website.
pub fn is_full_address(address: &str) -> bool {
    after_scheme(address.trim()).is_some_and(names_website)
}

/// Where web addresses stand in a text, without the punctuation after them.
pub fn addresses_in(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(next) = text[at..].find("http") {
        let start = at + next;
        let end = text[start..]
            .find(char::is_whitespace)
            .map_or(text.len(), |length| start + length);
        let address = text[start..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        let host = address
            .strip_prefix("https://")
            .or_else(|| address.strip_prefix("http://"));
        if host.is_some_and(|host| !host.is_empty()) {
            found.push(start..start + address.len());
        }
        at = end;
    }
    found
}

/// Whether it would be a full address with https:// before it.
pub fn lacks_only_scheme(address: &str) -> bool {
    let mut labels = address.trim().splitn(3, '.');
    let named = |label: Option<&str>| {
        label.is_some_and(|label| {
            label.starts_with(|letter: char| {
                letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-')
            })
        })
    };
    let first = labels.next();
    named(first)
        && first.is_some_and(|label| !label.contains(['/', ':', ' ', '@']))
        && named(labels.next())
}

fn after_scheme(address: &str) -> Option<&str> {
    ["https://", "http://"].into_iter().find_map(|scheme| {
        let start = address.get(..scheme.len())?;
        start
            .eq_ignore_ascii_case(scheme)
            .then(|| &address[scheme.len()..])
    })
}

/// Whether it starts with at least two names and a dot between them.
fn names_website(rest: &str) -> bool {
    let end = rest
        .find(|letter: char| letter == '/' || letter.is_whitespace())
        .unwrap_or(rest.len());
    let mut names = rest[..end].split('.');
    names.next().is_some_and(|name| !name.is_empty())
        && names.next().is_some_and(|name| !name.is_empty())
}

fn leads_to_whatsapp(address: &str) -> bool {
    let address = address.to_ascii_lowercase();
    address.match_indices("//").any(|(at, slashes)| {
        let host = &address[at + slashes.len()..];
        [
            "wa.me",
            "whatsapp.com",
            "api.whatsapp.com",
            "chat.whatsapp.com",
        ]
        .iter()
        .any(|whatsapp| host.starts_with(whatsapp))
    })
}

/// A country whose phone numbers Blank can tell apart from a mistyped one.
pub struct Country {
    pub name: &'static str,
    /// As Meta writes it in an account.
    short: &'static str,
    /// The calling code, without the plus.
    pub code: &'static str,
    wrong: &'static str,
}

/// The countries in the order the form offers them.
pub const COUNTRIES: [Country; 5] = [
    Country {
        name: "India",
        short: "IN",
        code: "91",
        wrong: "An Indian number has 10 digits.",
    },
    Country {
        name: "UAE",
        short: "AE",
        code: "971",
        wrong: "A UAE number has 8 or 9 digits.",
    },
    Country {
        name: "UK",
        short: "GB",
        code: "44",
        wrong: "A UK number has 10 digits after +44.",
    },
    Country {
        name: "US",
        short: "US",
        code: "1",
        wrong: "A US number has 10 digits.",
    },
    Country {
        name: "Singapore",
        short: "SG",
        code: "65",
        wrong: "A Singapore number has 8 digits.",
    },
];

/// The calling code of the country that Meta writes in an account, such as 91 for `IN`.
pub fn calling_code(short: &str) -> Option<&'static str> {
    let country = COUNTRIES.iter().find(|country| country.short == short)?;
    Some(country.code)
}

/// The country of a phone number: its calling code, and how many digits stand behind it at least
/// and at most.
pub fn country_of(phone: &str) -> Option<(&'static str, usize, usize)> {
    let digits = crate::digits(phone);
    let country = COUNTRIES
        .iter()
        .find(|country| digits.starts_with(country.code))?;
    let (least, most) = match country.code {
        "971" => (8, 9),
        "65" => (8, 8),
        _ => (10, 10),
    };
    Some((country.code, least, most))
}

/// A phone number of the owner's own records in the one form a chat keeps it in: `+` and
/// digits. Without a country it is one of the same country as `own`, a number of the business.
/// `None` when it can't be a phone number.
pub fn full_phone(written: &str, own: &str) -> Option<String> {
    let written = written.trim();
    let allowed = |letter: char| {
        letter.is_ascii_digit() || letter.is_whitespace() || "+().-".contains(letter)
    };
    if !written.chars().all(allowed) {
        return None;
    }
    let digits = crate::digits(written);
    let digits = digits.trim_start_matches('0');
    let whole = if written.starts_with('+') || written.starts_with("00") {
        digits.to_string()
    } else {
        let (code, least, most) = country_of(own)?;
        let fits = |rest: &str| (least..=most).contains(&rest.len());
        if fits(digits) {
            format!("{code}{digits}")
        } else {
            digits.strip_prefix(code).filter(|rest| fits(rest))?;
            digits.to_string()
        }
    };
    (7..=15).contains(&whole.len()).then(|| format!("+{whole}"))
}

impl Country {
    fn takes(&self, digits: &str) -> bool {
        let all_digits = digits.bytes().all(|byte| byte.is_ascii_digit());
        let toll_free = digits
            .strip_prefix("1800")
            .is_some_and(|rest| matches!(rest.len(), 6 | 7));
        all_digits
            && match self.code {
                "91" => digits.len() == 10 || toll_free,
                "971" => matches!(digits.len(), 8 | 9),
                "65" => digits.len() == 8,
                _ => digits.len() == 10,
            }
    }
}

/// What is wrong with a phone number. The code is the country chosen beside it; without one the
/// number has to bring its own.
pub fn wrong_phone(phone: &str, code: &str) -> Option<&'static str> {
    let phone: String = phone
        .chars()
        .filter(|letter| !letter.is_whitespace() && !matches!(letter, '(' | ')' | '-'))
        .collect();
    if phone.is_empty() {
        return Some(ENTER_PHONE);
    }
    let code = code.trim_start_matches('+');
    let own = COUNTRIES
        .iter()
        .filter(|country| code.is_empty() || country.code == code)
        .find_map(|country| {
            let digits = phone.strip_prefix('+')?.strip_prefix(country.code)?;
            Some((country, digits.to_string()))
        });
    let named = || {
        let country = COUNTRIES.iter().find(|country| country.code == code)?;
        Some((country, phone.trim_start_matches('+').to_string()))
    };
    match own.or_else(named) {
        Some((country, digits)) => (!country.takes(&digits)).then_some(country.wrong),
        None => (!is_phone(&phone)).then_some(WITH_COUNTRY_CODE),
    }
}

/// Whether it is a phone number with its country code.
pub fn is_phone(phone: &str) -> bool {
    let Some(rest) = phone.trim().strip_prefix('+') else {
        return false;
    };
    rest.starts_with(|first: char| first.is_ascii_digit())
        && (8..=18).contains(&rest.chars().count())
        && rest
            .chars()
            .all(|letter| letter.is_ascii_digit() || letter == '-' || letter.is_whitespace())
}

/// The area codes behind +1 that aren't in the United States: Canada, and then the islands.
pub const NOT_IN_THE_US: [u16; 79] = [
    204, 226, 236, 249, 250, 257, 263, 289, 306, 343, 354, 365, 367, 368, 382, 387, 403, 416, 418,
    428, 431, 437, 438, 450, 460, 468, 474, 506, 514, 519, 548, 579, 581, 584, 587, 604, 613, 639,
    647, 672, 683, 705, 709, 742, 753, 778, 780, 782, 807, 819, 825, 867, 873, 879, 902, 905, 942,
    242, 246, 264, 268, 284, 345, 441, 473, 649, 658, 664, 721, 758, 767, 784, 809, 829, 849, 868,
    869, 876, 600,
];

/// Whether a phone number with its country code is one of the United States. Meta delivers no
/// offers to them.
pub fn is_us_phone(phone: &str) -> bool {
    let digits = crate::digits(phone);
    let area = digits.strip_prefix('1').filter(|rest| rest.len() == 10);
    let area = area.and_then(|rest| rest[..3].parse::<u16>().ok());
    area.is_some_and(|area| !NOT_IN_THE_US.contains(&area))
}

/// Whether it looks like an email address.
pub fn is_email(address: &str) -> bool {
    let address = address.trim();
    let Some((name, place)) = address.split_once('@') else {
        return false;
    };
    let dotted = place
        .char_indices()
        .any(|(at, letter)| letter == '.' && at > 0 && at + 1 < place.len());
    !name.is_empty() && dotted && !place.contains('@') && !address.contains(char::is_whitespace)
}
