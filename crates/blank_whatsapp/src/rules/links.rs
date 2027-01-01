//! What can be wrong with links, new chats, greetings for ads and sign-up links.

use crate::{
    ChatCommand, Refusal, SaveAdGreeting, SaveLink, SaveSignupLink, SetNewChat, digits, refusals,
    rules::{
        EMPTY,
        emoji::has_emoji,
        text::{brackets, length, repeated, too_long, written},
    },
};

pub const LONGEST_NAME: usize = 60;
pub const LONGEST_FIRST_MESSAGE: usize = 140;
/// The most links one number can have.
pub const MOST_LINKS: u64 = 2000;
pub const MOST_QUESTIONS: usize = 4;
pub const LONGEST_QUESTION: usize = 80;
pub const MOST_COMMANDS: usize = 30;
pub const LONGEST_COMMAND: usize = 32;
pub const LONGEST_COMMAND_TEXT: usize = 256;
pub const LONGEST_GREETING: usize = 1024;
pub const LONGEST_SIGNUP_NAME: usize = 256;
pub const LONGEST_SIGNUP_TEXT: usize = 300;
pub const LONGEST_PROMO_CODE: usize = 50;

/// The variable that puts the code into the message after a sign-up.
pub const PROMO_CODE: &str = "promo_code";

pub fn check_link(link: &SaveLink, name_taken: bool) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if link.name.trim().is_empty() {
        let why = "Enter a name, like the place where you'll put it.";
        wrong.push(Refusal::empty("name", why));
    } else if name_taken {
        let taken = refusals::name_taken("a link");
        wrong.push(taken.next("change that one, or another name"));
    }
    wrong.extend(too_long("name", &link.name, LONGEST_NAME));
    wrong.extend(too_long(
        "first_message",
        &link.first_message,
        LONGEST_FIRST_MESSAGE,
    ));
    wrong
}

/// A number has all the links Meta allows.
pub fn too_many_links(number: &str) -> Refusal {
    Refusal::at(
        "number",
        format!(
            "{number} has 2,000 links, and Meta doesn't allow more for one number. Delete a link \
             or choose another number."
        ),
    )
    .next("remove_link")
}

pub fn check_new_chat(chat: &SetNewChat) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    check_questions(chat.questions.as_deref().unwrap_or_default(), &mut wrong);
    check_commands(chat.commands.as_deref().unwrap_or_default(), &mut wrong);
    wrong
}

fn check_questions(questions: &[String], wrong: &mut Vec<Refusal>) {
    let at = "questions";
    if questions.iter().any(|question| has_emoji(question)) {
        wrong.push(Refusal::at(at, "A question can't have emojis.").next("words only"));
    }
    if questions.len() > MOST_QUESTIONS {
        let why = format!("{} of {MOST_QUESTIONS} questions", questions.len());
        wrong.push(Refusal::at(at, why));
    }
    wrong.extend(
        questions
            .iter()
            .find_map(|question| too_long(at, question, LONGEST_QUESTION)),
    );
}

fn check_commands(commands: &[ChatCommand], wrong: &mut Vec<Refusal>) {
    let at = "commands";
    let mut no = |why: &str| wrong.push(Refusal::at(at, why));
    if commands
        .iter()
        .any(|command| has_emoji(&command.name) || has_emoji(&command.does))
    {
        no("A command can't have emojis.");
    }
    if !repeated(commands.iter().map(|command| command.name.as_str())).is_empty() {
        no("Two commands can't have the same name.");
    }
    let is_half =
        |command: &ChatCommand| command.name.trim().is_empty() != command.does.trim().is_empty();
    if commands.iter().any(is_half) {
        no("Give every command a name and a short description.");
    }
    if commands.len() > MOST_COMMANDS {
        no(&format!("{} of {MOST_COMMANDS} commands", commands.len()));
    }
    wrong.extend(commands.iter().find_map(|command| {
        too_long(at, &command.name, LONGEST_COMMAND)
            .or_else(|| too_long(at, &command.does, LONGEST_COMMAND_TEXT))
    }));
}

pub fn check_ad_greeting(greeting: &SaveAdGreeting, name_taken: bool) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if greeting.name.trim().is_empty() {
        let why = "Enter a name. You'll look for it in Ads Manager.";
        wrong.push(Refusal::empty("name", why));
    } else if name_taken {
        wrong.push(refusals::name_taken("a greeting"));
    }
    wrong.extend(too_long("name", &greeting.name, LONGEST_NAME));
    if greeting.text.trim().is_empty() {
        wrong.push(Refusal::empty("text", "Enter the greeting."));
    }
    wrong.extend(too_long("text", &greeting.text, LONGEST_GREETING));
    check_questions(&greeting.questions, &mut wrong);
    wrong.extend(too_long(
        "first_message",
        &greeting.first_message,
        LONGEST_FIRST_MESSAGE,
    ));
    wrong
}

pub fn check_signup_link(link: &SaveSignupLink) -> Vec<Refusal> {
    let mut wrong: Vec<Refusal> = [
        (
            "name",
            &link.name,
            "Enter a name, like the place where you'll put the link.",
        ),
        (
            "sign_up_for",
            &link.sign_up_for,
            "Enter what people sign up for.",
        ),
        (
            "message",
            &link.message,
            "Enter the message they get afterwards.",
        ),
        (
            "privacy_policy",
            &link.privacy_policy,
            "Meta needs the address of your privacy policy.",
        ),
        ("save_in", &link.save_in, EMPTY),
    ]
    .into_iter()
    .filter(|(_, value, _)| value.trim().is_empty())
    .map(|(at, _, why)| Refusal::empty(at, why).next("ask the person for it"))
    .collect();
    wrong.extend(too_long("name", &link.name, LONGEST_SIGNUP_NAME));
    wrong.extend(too_long(
        "sign_up_for",
        &link.sign_up_for,
        LONGEST_SIGNUP_TEXT,
    ));
    wrong.extend(too_long("message", &link.message, LONGEST_SIGNUP_TEXT));
    let policy = link.privacy_policy.trim();
    if !policy.is_empty() && !is_site(policy, &["https://", "http://"]) {
        let why = "The address must start with http:// or https://.";
        wrong.push(Refusal::at("privacy_policy", why));
    }
    let website = link.website.trim();
    if !website.is_empty() && !is_site(website, &["https://"]) {
        wrong.push(Refusal::at(
            "website",
            "The address must start with https://.",
        ));
    }
    let used: Vec<&str> = brackets(&link.message)
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    if let Some(unknown) = used.iter().find(|name| **name != PROMO_CODE) {
        let (unknown, code) = (written(unknown), written(PROMO_CODE));
        let why = format!("{unknown} won't work here. Use {code}.");
        wrong.push(Refusal::at("message", why));
    }
    if used.contains(&PROMO_CODE) && link.code.trim().is_empty() {
        wrong.push(Refusal::at(
            "code",
            "The message uses a code. Enter it here.",
        ));
    } else if !link
        .code
        .chars()
        .all(|letter| letter.is_ascii_alphanumeric())
    {
        wrong.push(Refusal::at("code", "Letters and numbers only."));
    }
    wrong.extend(too_long("code", &link.code, LONGEST_PROMO_CODE));
    wrong
}

/// The calling codes of the countries in which nobody can sign up: the European Economic Area,
/// the United Kingdom, Brazil, Japan, South Korea, Nigeria, South Africa and Turkey.
const NO_SIGNUP: [&str; 37] = [
    "30", "31", "32", "33", "34", "36", "39", "40", "43", "45", "46", "47", "48", "49", "351",
    "352", "353", "354", "356", "357", "358", "359", "370", "371", "372", "385", "386", "420",
    "421", "423", "44", "55", "81", "82", "234", "27", "90",
];

/// Whether Meta lets people sign up through a link with this phone number of the business.
pub fn can_sign_up_with(phone: &str) -> bool {
    let digits = digits(phone);
    !NO_SIGNUP.iter().any(|code| digits.starts_with(code))
}

/// An address with one of these starts, a name, and something after a dot.
fn is_site(address: &str, starts: &[&str]) -> bool {
    let rest = starts.iter().find_map(|start| address.strip_prefix(start));
    rest.and_then(|rest| rest.split_once('.'))
        .is_some_and(|(name, after)| {
            let no_spaces = !address.contains(char::is_whitespace);
            no_spaces && length(name) > 0 && !name.contains('/') && !after.is_empty()
        })
}
