//! What Meta says in a call by itself: the greeting of a voicemail and why a call is recorded.

use crate::RecordedAs;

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

/// What both people hear before a call is recorded, written down, or both, in front of the
/// reason. In the order of [`CALL_LANGUAGES`].
const BEFORE_RECORDING: [[&str; 3]; 13] = [
    [
        "This call will be recorded for:",
        "This call will be transcribed for:",
        "This call will be recorded and transcribed for:",
    ],
    [
        "Deze oproep wordt opgenomen voor:",
        "Deze oproep wordt getranscribeerd voor:",
        "Deze oproep wordt opgenomen en getranscribeerd voor:",
    ],
    [
        "Cet appel sera enregistré pour :",
        "Cet appel sera transcrit pour :",
        "Cet appel sera enregistré et transcrit pour :",
    ],
    [
        "Dieser Anruf wird aufgezeichnet für:",
        "Dieser Anruf wird transkribiert für:",
        "Dieser Anruf wird aufgezeichnet und transkribiert für:",
    ],
    [
        "यह कॉल इन उद्देश्यों के लिए रिकॉर्ड की जाएगी:",
        "इस कॉल को इन उद्देश्यों के लिए ट्रांसक्राइब किया जाएगा:",
        "यह कॉल इन उद्देश्यों के लिए रिकॉर्ड और ट्रांसक्राइब की जाएगी:",
    ],
    [
        "Telepon ini akan direkam untuk:",
        "Telepon ini akan ditranskripsikan untuk:",
        "Telepon ini akan direkam dan ditranskripsikan untuk:",
    ],
    [
        "Questa chiamata verrà registrata per:",
        "Questa chiamata verrà trascritta per:",
        "Questa chiamata verrà registrata e trascritta per:",
    ],
    [
        "ಈ ಕರೆಯನ್ನು ಇದಕ್ಕಾಗಿ ರೆಕಾರ್ಡ್ ಮಾಡಲಾಗುತ್ತದೆ:",
        "ಈ ಕರೆಯನ್ನು ಇದಕ್ಕಾಗಿ ಟ್ರಾನ್ಸ್‌ಕ್ರೈಬ್ ಮಾಡಲಾಗುತ್ತದೆ:",
        "ಈ ಕರೆಯನ್ನು ರೆಕಾರ್ಡ್ ಮಾಡಲಾಗುತ್ತದೆ ಮತ್ತು ಟ್ರಾನ್ಸ್‌ಕ್ರೈಬ್ ಮಾಡಲಾಗುತ್ತದೆ:",
    ],
    [
        "Esta ligação será gravada para:",
        "Esta ligação será transcrita para:",
        "Esta ligação será gravada e transcrita para:",
    ],
    [
        "Esta llamada se grabará para:",
        "Esta llamada se transcribirá para:",
        "Esta llamada se grabará y transcribirá con el siguiente fin:",
    ],
    [
        "Esta llamada se grabará con este fin:",
        "Esta llamada se transcribirá con este fin:",
        "Esta llamada se grabará y transcribirá con este fin:",
    ],
    [
        "ఈ కాల్‌ను దీని కోసం రికార్డ్ చేయడం జరుగుతుంది:",
        "ఈ కాల్‌ను దీని కోసం ట్రాన్స్‌క్రైబ్ చేయడం జరుగుతుంది:",
        "ఈ కాల్‌ను దీని కోసం రికార్డ్ చేసి, ట్రాన్స్‌క్రైబ్ చేయడం జరుగుతుంది:",
    ],
    [
        "Cuộc gọi này sẽ được ghi âm để:",
        "Cuộc gọi này sẽ được chép lời để:",
        "Cuộc gọi này sẽ được ghi âm và chép lời để:",
    ],
];

/// What both people hear in front of the reason, in a language of [`CALL_LANGUAGES`].
pub fn before_recording(language: &str, keep: RecordedAs) -> Option<&'static str> {
    let known = CALL_LANGUAGES
        .iter()
        .position(|(name, _)| *name == language)?;
    let [sound, text, both] = BEFORE_RECORDING.get(known)?;
    Some(match keep {
        RecordedAs::Sound => sound,
        RecordedAs::Text => text,
        RecordedAs::SoundAndText => both,
    })
}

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
