//! Reading Gmail's messages, labels and details over IMAP.

use std::{
    collections::{BTreeMap, HashSet},
    io,
    sync::Mutex,
};

use async_imap::imap_proto::{AttributeValue, Response, Status};

use super::parts::{self, Plan};
use super::{ImapSession, map_imap};
use crate::{Attachment, Email, Error, Folder, Party, Place, parse_raw};

/// What one fetch of a message's Gmail details gives.
#[derive(Clone, Debug)]
pub(super) struct Meta {
    pub uid: u32,
    pub msgid: u64,
    pub thread: u64,
    pub flags: Vec<String>,
    pub labels: Vec<String>,
    pub internal_date: Option<i64>,
    pub modseq: Option<u64>,
}

impl Meta {
    pub fn is_read(&self) -> bool {
        self.flags
            .iter()
            .any(|flag| flag.eq_ignore_ascii_case("\\Seen"))
    }
}

/// Every message in `set` with its uid, flags, labels and Gmail ids, or only
/// the messages changed after `since` when that is given.
pub(super) async fn fetch_metadata(
    session: &mut ImapSession,
    set: &str,
    since: Option<u64>,
) -> Result<Vec<Meta>, Error> {
    let mut command = format!(
        "UID FETCH {set} (UID FLAGS INTERNALDATE X-GM-MSGID X-GM-THRID X-GM-LABELS MODSEQ)"
    );
    if let Some(modseq) = since {
        command.push_str(&format!(" (CHANGEDSINCE {modseq})"));
    }
    let id = session.run_command(command).await.map_err(map_imap)?;
    let mut metas = Vec::new();
    loop {
        let Some(resp) = session.read_response().await.map_err(map_read)? else {
            return Err(Error::Unreachable);
        };
        match resp.parsed() {
            Response::Fetch(_, attrs) => {
                if let Some(meta) = read_attrs(attrs) {
                    metas.push(meta);
                }
            }
            Response::Done { tag, status, .. } if *tag == id => {
                if *status != Status::Ok {
                    return Err(Error::Other("the mailbox refused a fetch".to_string()));
                }
                break;
            }
            _ => {}
        }
    }
    Ok(metas)
}

fn read_attrs(attrs: &[AttributeValue<'_>]) -> Option<Meta> {
    let mut meta = Meta {
        uid: 0,
        msgid: 0,
        thread: 0,
        flags: Vec::new(),
        labels: Vec::new(),
        internal_date: None,
        modseq: None,
    };
    for attr in attrs {
        match attr {
            AttributeValue::Uid(uid) => meta.uid = *uid,
            AttributeValue::Flags(flags) => {
                meta.flags = flags.iter().map(|flag| unquote(flag)).collect();
            }
            AttributeValue::InternalDate(date) => {
                meta.internal_date = parse_internal_date(date);
            }
            AttributeValue::GmailMsgId(msgid) => meta.msgid = *msgid,
            AttributeValue::GmailThrId(thread) => meta.thread = *thread,
            AttributeValue::GmailLabels(labels) => {
                meta.labels = labels.iter().map(|label| unquote(label)).collect();
            }
            AttributeValue::ModSeq(modseq) => meta.modseq = Some(*modseq),
            _ => {}
        }
    }
    (meta.uid != 0).then_some(meta)
}

/// What the mail library writes when Gmail's answer is one it cannot read.
const UNREADABLE: &str = "during parsing of";

/// Tells a lost connection apart from an answer that could not be read. The answer's own
/// words stay out of the error, since the log must not hold anybody's email.
pub(super) fn map_read(err: io::Error) -> Error {
    if err.to_string().contains(UNREADABLE) {
        Error::Other("the mail server gave an answer that could not be read".to_string())
    } else {
        Error::Unreachable
    }
}

/// The email whose answer could not be read: the one the answer names, or else the first
/// one asked for that did not come. Answers come in the order of their UIDs.
fn unreadable_uid(err: &io::Error, asked: &[u32], came: &[Detail]) -> Option<u32> {
    let text = err.to_string();
    let (_, answer) = text.split_once(UNREADABLE)?;
    answer
        .split("UID ")
        .skip(1)
        .find_map(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok().filter(|uid| asked.contains(uid))
        })
        .or_else(|| {
            let mut left: Vec<u32> = asked.to_vec();
            left.retain(|uid| came.iter().all(|detail| detail.meta.uid != *uid));
            left.into_iter().min()
        })
}

/// Undoes the backslash quoting of a word read from inside IMAP quotes.
pub(super) fn unquote(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Headers, structure and sizes of one email, without its body or files.
#[derive(Clone, Debug)]
pub(super) struct Detail {
    pub meta: Meta,
    pub header: Vec<u8>,
    pub plan: Plan,
    pub size: u32,
}

/// Fetches the headers, structure and size of every message in `uids` with one command.
/// An email whose structure cannot be read is put in `odd`, and the connection is lost.
async fn fetch_details(
    session: &mut ImapSession,
    uids: &[u32],
    odd: &Mutex<HashSet<u32>>,
) -> Result<Vec<Detail>, Error> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let set = uid_set(uids);
    let id = session
        .run_command(format!(
            "UID FETCH {set} (UID FLAGS INTERNALDATE X-GM-MSGID X-GM-THRID X-GM-LABELS MODSEQ RFC822.SIZE BODYSTRUCTURE BODY.PEEK[HEADER])"
        ))
        .await
        .map_err(map_imap)?;
    let mut details = Vec::new();
    loop {
        let resp = match session.read_response().await {
            Ok(Some(resp)) => resp,
            Ok(None) => return Err(Error::Unreachable),
            Err(err) => {
                if let Some(uid) = unreadable_uid(&err, uids, &details) {
                    odd.lock().expect("the odd emails").insert(uid);
                }
                return Err(map_read(err));
            }
        };
        match resp.parsed() {
            Response::Fetch(_, attrs) => {
                let Some(meta) = read_attrs(attrs) else {
                    continue;
                };
                let mut header = Vec::new();
                let mut size = 0u32;
                let mut plan = None;
                for attr in attrs {
                    match attr {
                        AttributeValue::Rfc822Size(value) => size = *value,
                        AttributeValue::BodyStructure(structure) => {
                            plan = Some(parts::plan(structure));
                        }
                        AttributeValue::BodySection {
                            data: Some(data), ..
                        } => header = data.to_vec(),
                        _ => {}
                    }
                }
                details.push(Detail {
                    meta,
                    header,
                    plan: plan.unwrap_or(Plan {
                        bodies: Vec::new(),
                        attachments: Vec::new(),
                    }),
                    size,
                });
            }
            Response::Done { tag, status, .. } if *tag == id => {
                if *status != Status::Ok {
                    return Err(Error::Other("the mailbox refused a fetch".to_string()));
                }
                break;
            }
            _ => {}
        }
    }
    Ok(details)
}

pub(super) fn uid_set(uids: &[u32]) -> String {
    uids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Fetches whole messages, keeping them small enough to be safe.
pub(super) async fn fetch_whole(
    session: &mut ImapSession,
    uids: &[u32],
) -> Result<BTreeMap<u32, Vec<u8>>, Error> {
    fetch_bodies(
        session,
        &format!("UID FETCH {} (UID BODY.PEEK[])", uid_set(uids)),
    )
    .await
}

/// Fetches one section (a text body or one attachment) for many emails at once.
pub(super) async fn fetch_section(
    session: &mut ImapSession,
    uids: &[u32],
    section: &str,
) -> Result<BTreeMap<u32, Vec<u8>>, Error> {
    fetch_bodies(
        session,
        &format!("UID FETCH {} (UID BODY.PEEK[{section}])", uid_set(uids)),
    )
    .await
}

async fn fetch_bodies(
    session: &mut ImapSession,
    command: &str,
) -> Result<BTreeMap<u32, Vec<u8>>, Error> {
    let id = session.run_command(command).await.map_err(map_imap)?;
    let mut bodies = BTreeMap::new();
    loop {
        let Some(resp) = session.read_response().await.map_err(map_read)? else {
            return Err(Error::Unreachable);
        };
        match resp.parsed() {
            Response::Fetch(_, attrs) => {
                let mut uid = None;
                let mut data = None;
                for attr in attrs {
                    match attr {
                        AttributeValue::Uid(value) => uid = Some(*value),
                        AttributeValue::BodySection {
                            data: Some(bytes), ..
                        } => data = Some(bytes.to_vec()),
                        _ => {}
                    }
                }
                if let (Some(uid), Some(bytes)) = (uid, data) {
                    bodies.insert(uid, bytes);
                }
            }
            Response::Done { tag, status, .. } if *tag == id => {
                if *status != Status::Ok {
                    return Err(Error::Other("the mailbox refused a fetch".to_string()));
                }
                break;
            }
            _ => {}
        }
    }
    Ok(bodies)
}

/// A whole message larger than this is fetched by its text parts only.
const SMALL_WHOLE: u32 = 64 * 1024;

/// Fetches many emails with as few commands as their structures allow:
/// headers and structures together, whole small text-only messages together,
/// and text parts grouped by their section. Attachments are never fetched.
pub(super) async fn fetch_emails(
    session: &mut ImapSession,
    items: &[(Meta, Folder)],
    uidvalidity: u32,
    allow_whole: bool,
    odd: &Mutex<HashSet<u32>>,
) -> Result<Vec<Email>, Error> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let (odd_uids, uids): (Vec<u32>, Vec<u32>) = {
        let odd = odd.lock().expect("the odd emails");
        items
            .iter()
            .map(|(meta, _)| meta.uid)
            .partition(|uid| odd.contains(uid))
    };
    let details: BTreeMap<u32, Detail> = fetch_details(session, &uids, odd)
        .await?
        .into_iter()
        .map(|detail| (detail.meta.uid, detail))
        .collect();
    let mut whole_uids = Vec::new();
    let mut by_section: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for (meta, _) in items {
        let Some(detail) = details.get(&meta.uid) else {
            continue;
        };
        if allow_whole && is_small_text_only(detail) {
            whole_uids.push(meta.uid);
        } else {
            for leaf in &detail.plan.bodies {
                let group = by_section.entry(leaf.section.clone()).or_default();
                if !group.contains(&meta.uid) {
                    group.push(meta.uid);
                }
            }
        }
    }
    let whole = if whole_uids.is_empty() {
        BTreeMap::new()
    } else {
        fetch_whole(session, &whole_uids).await?
    };
    let mut bodies: BTreeMap<(u32, String), Vec<u8>> = BTreeMap::new();
    for (section, section_uids) in &by_section {
        for (uid, bytes) in fetch_section(session, section_uids, section).await? {
            bodies.insert((uid, section.clone()), bytes);
        }
    }
    let mut odd_emails = BTreeMap::new();
    for uid in odd_uids {
        odd_emails.extend(fetch_whole(session, &[uid]).await?);
    }
    let mut emails = Vec::with_capacity(items.len());
    for (meta, folder) in items {
        if let Some(raw) = odd_emails.get(&meta.uid) {
            emails.push(build_odd_email(raw, meta, *folder, uidvalidity));
            continue;
        }
        let email = match details.get(&meta.uid) {
            Some(detail) if allow_whole && is_small_text_only(detail) => match whole.get(&meta.uid)
            {
                Some(raw) => build_raw_email(raw, meta, *folder),
                None => build_from_detail(detail, meta, *folder, uidvalidity, &bodies),
            },
            Some(detail) => build_from_detail(detail, meta, *folder, uidvalidity, &bodies),
            None => fallback_email(meta, *folder),
        };
        emails.push(email);
    }
    Ok(emails)
}

fn is_small_text_only(detail: &Detail) -> bool {
    detail.plan.attachments.is_empty() && detail.size <= SMALL_WHOLE
}

/// An email read without its structure. Its attachments are found by their place in the
/// whole email, as there are no part numbers to ask for.
fn build_odd_email(raw: &[u8], meta: &Meta, folder: Folder, uidvalidity: u32) -> Email {
    let mut email = build_whole_email(raw, meta, folder);
    for (index, attachment) in email.attachments.iter_mut().enumerate() {
        attachment.fetch = Place(serde_json::json!({
            "uidvalidity": uidvalidity,
            "uid": meta.uid,
            "msgid": meta.msgid,
            "whole": index,
        }));
    }
    email
}

fn build_raw_email(raw: &[u8], meta: &Meta, folder: Folder) -> Email {
    let mut email = build_whole_email(raw, meta, folder);
    email.attachments.clear();
    email
}

fn build_whole_email(raw: &[u8], meta: &Meta, folder: Folder) -> Email {
    let mut email =
        parse_raw(raw, folder, meta.is_read()).unwrap_or_else(|_| fallback_email(meta, folder));
    email.provider_id = meta.msgid.to_string();
    email.provider_thread_id = meta.thread.to_string();
    if email.time == 0 {
        email.time = meta.internal_date.unwrap_or(0);
    }
    email
}

fn build_from_detail(
    detail: &Detail,
    meta: &Meta,
    folder: Folder,
    uidvalidity: u32,
    bodies: &BTreeMap<(u32, String), Vec<u8>>,
) -> Email {
    let mut email = if detail.header.is_empty() {
        fallback_email(meta, folder)
    } else {
        parse_raw(&detail.header, folder, meta.is_read())
            .unwrap_or_else(|_| fallback_email(meta, folder))
    };
    email.provider_id = meta.msgid.to_string();
    email.provider_thread_id = meta.thread.to_string();
    if email.time == 0 {
        email.time = meta.internal_date.unwrap_or(0);
    }
    let mut texts = Vec::new();
    for leaf in &detail.plan.bodies {
        let Some(raw) = bodies.get(&(meta.uid, leaf.section.clone())) else {
            continue;
        };
        let wrapped = parts::text_message(leaf, raw);
        if let Ok(parsed) = parse_raw(&wrapped, Folder::Archive, false)
            && !parsed.text.is_empty()
        {
            texts.push(parsed.text);
        }
    }
    email.text = texts.join("\n");
    email.attachments = detail
        .plan
        .attachments
        .iter()
        .map(|leaf| Attachment {
            name: leaf.filename.clone().unwrap_or_default(),
            mime_type: leaf.mime_type.clone(),
            size: leaf.octets,
            fetch: Place(serde_json::json!({
                "uidvalidity": uidvalidity,
                "uid": meta.uid,
                "msgid": meta.msgid,
                "section": leaf.section,
                "encoding": leaf.encoding,
            })),
        })
        .collect();
    email
}

/// Which folder Blank keeps this email in, or nothing for drafts, spam and trash.
pub(super) fn folder_of(meta: &Meta) -> Option<Folder> {
    let has = |name: &str| {
        meta.labels
            .iter()
            .chain(meta.flags.iter())
            .any(|label| label.eq_ignore_ascii_case(name))
    };
    if has("\\Draft") || has("[Gmail]/Drafts") || has("\\Trash") || has("[Gmail]/Trash") {
        return None;
    }
    if has("\\Spam") || has("\\Junk") || has("[Gmail]/Spam") || has("[Gmail]/Junk") {
        return None;
    }
    if has("\\Sent") || has("[Gmail]/Sent Mail") {
        Some(Folder::Sent)
    } else if has("\\Inbox") || has("INBOX") {
        Some(Folder::Inbox)
    } else {
        Some(Folder::Archive)
    }
}

fn fallback_email(meta: &Meta, folder: Folder) -> Email {
    Email {
        provider_id: meta.msgid.to_string(),
        provider_thread_id: meta.thread.to_string(),
        message_id: None,
        in_reply_to: None,
        references: None,
        folder,
        from: Party::new(None, ""),
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: String::new(),
        text: String::new(),
        time: meta.internal_date.unwrap_or(0),
        read: meta.is_read(),
        attachments: Vec::new(),
    }
}

fn parse_internal_date(text: &str) -> Option<i64> {
    let mut parts = text.split_whitespace();
    let date = parts.next()?;
    let time = parts.next()?;
    let zone = parts.next()?;
    let mut date_parts = date.split('-');
    let day: i64 = date_parts.next()?.parse().ok()?;
    let month = month_number(date_parts.next()?)?;
    let year: i64 = date_parts.next()?.parse().ok()?;
    let mut time_parts = time.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    let second: i64 = time_parts.next()?.parse().ok()?;
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let digits: String = zone.chars().filter(|ch| ch.is_ascii_digit()).collect();
    let offset = if digits.len() >= 4 {
        let z_hour: i64 = digits[..2].parse().ok()?;
        let z_minute: i64 = digits[2..4].parse().ok()?;
        sign * (z_hour * 3600 + z_minute * 60)
    } else {
        0
    };
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

fn month_number(name: &str) -> Option<i64> {
    [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|month| name.eq_ignore_ascii_case(month))
    .map(|index| index as i64 + 1)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta_with_labels(labels: &[&str]) -> Meta {
        Meta {
            uid: 1,
            msgid: 1,
            thread: 1,
            flags: Vec::new(),
            labels: labels.iter().map(|label| unquote(label)).collect(),
            internal_date: None,
            modseq: None,
        }
    }

    #[test]
    fn an_unreadable_answer_names_its_email() {
        let answer = io::Error::other(format!(
            "Error {UNREADABLE} {:?}",
            "* 5 FETCH (X-GM-LABELS (\"UID 3\") UID 9 BODYSTRUCTURE (\"MIXED\" NIL))"
        ));
        assert_eq!(unreadable_uid(&answer, &[7, 9], &[]), Some(9));
        let nameless = io::Error::other(format!("Error {UNREADABLE} \"* 5 FETCH (\""));
        assert_eq!(unreadable_uid(&nameless, &[9, 7], &[]), Some(7));
        let lost = io::Error::from(io::ErrorKind::ConnectionReset);
        assert_eq!(unreadable_uid(&lost, &[7, 9], &[]), None);
        assert_eq!(map_read(lost), Error::Unreachable);
    }

    #[test]
    fn quoted_gmail_words_are_unquoted() {
        assert_eq!(unquote(r"\\Inbox"), r"\Inbox");
        assert_eq!(unquote(r#"My \"label\""#), "My \"label\"");
        assert_eq!(unquote(r"\Seen"), r"\Seen");
        assert_eq!(
            folder_of(&meta_with_labels(&[r"\\Inbox", r#"My label"#])),
            Some(Folder::Inbox)
        );
        assert_eq!(
            folder_of(&meta_with_labels(&[r"\\Sent", r"\\Inbox"])),
            Some(Folder::Sent)
        );
        assert_eq!(folder_of(&meta_with_labels(&[r"\\Draft"])), None);
        assert_eq!(
            folder_of(&meta_with_labels(&["Important"])),
            Some(Folder::Archive)
        );
    }
}
