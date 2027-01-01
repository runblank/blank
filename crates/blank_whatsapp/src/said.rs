//! What Meta says in a call by itself: the greeting of a voicemail and why a call is recorded.

/// The languages Meta says it in, each by its name and Meta's code.
pub const CALL_LANGUAGES: [(&str, &str); 13] = [
    ("English", "en"),
    ("Dutch", "nl"),
    ("French", "fr"),
    ("German", "de"),
    ("Hindi", "hi"),
    ("Indonesian", "id"),
    ("Italian", "it"),
    ("Kannada", "kn"),
    ("Portuguese (Brazil)", "pt"),
    ("Spanish (Latin America)", "es"),
    ("Spanish (Spain)", "es_ES"),
    ("Telugu", "te"),
    ("Vietnamese", "vi"),
];

/// Meta's greetings for a voicemail, each by Meta's name and its words in English.
pub const GREETINGS: [(&str, &str); 3] = [
    ("STANDARD", "Thank you for calling. Please leave a message."),
    (
        "REGRET",
        "Sorry we missed your call. Please leave a message.",
    ),
    ("BUSY", "We are currently busy. Please leave a message."),
];

/// A language of calls by its name or its code, as both. English in one country is English.
pub fn call_language(named: &str) -> Option<(&'static str, &'static str)> {
    let named = named.trim();
    let is = |named: &str| {
        let mut all = CALL_LANGUAGES.into_iter();
        all.find(|(name, code)| *code == named || name.eq_ignore_ascii_case(named))
    };
    is(named).or_else(|| is(named.split_once('_')?.0))
}

/// One of Meta's greetings by Meta's name or by its first words, as both.
pub fn greeting(said: &str) -> Option<(&'static str, &'static str)> {
    let said = said.trim().to_lowercase();
    let is = |(name, words): &(&str, &str)| {
        name.to_lowercase() == said || words.to_lowercase().starts_with(&said)
    };
    GREETINGS.into_iter().find(is).filter(|_| !said.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greetings_are_known_by_their_first_words() {
        let busy = Some(GREETINGS[2]);
        assert_eq!(greeting("we are currently busy"), busy);
        assert_eq!(greeting("BUSY"), busy);
        assert_eq!(greeting(""), None);
        assert_eq!(greeting("whatsapp/a/Hello.ogg"), None);
        assert_eq!(call_language("en_GB"), Some(("English", "en")));
        assert_eq!(call_language("es_ES").unwrap().0, "Spanish (Spain)");
        assert_eq!(call_language("Klingon"), None);
    }
}
