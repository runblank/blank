//! What Meta makes of an offer when it may change it, as far as that can be foretold: Meta
//! itself decides for every person anew.

use std::ops::Range;

use blank_ui::whatsapp::{ChangedOffer, Formatted};
use blank_whatsapp::{ButtonKind, OfferChanges, SentTemplate};

/// How long a sentence can be that stands as a headline, in letters.
const LONGEST_HEADLINE: usize = 40;

/// How many words of a longer one stay behind a promotion.
const WORDS_BEHIND: usize = 3;

/// The offer as it looks after `changes`. `website` is the one of the business, without the
/// front of its address.
pub fn changed(offer: &SentTemplate, website: Option<&str>, changes: OfferChanges) -> ChangedOffer {
    let button = offer.buttons.first();
    let behind = button.filter(|button| button.kind == ButtonKind::Website);
    // What leads to the website stands last, also when the offer only has a button for it.
    let (body, address, line) = match with_address(&offer.body) {
        Some((sentence, address)) => {
            let line = offer.body[sentence.clone()].trim().to_string();
            let mut body = offer.body.clone();
            body.replace_range(sentence, "");
            (body, Some(address), line)
        }
        None => {
            let own = website.map(|website| format!("https://{website}"));
            let address = behind.map(|button| button.value.clone()).or(own);
            let line = address.clone().unwrap_or_default();
            (offer.body.clone(), address, line)
        }
    };
    let plain = Formatted::new(&body).text().trim_end().to_string();
    let promotion = promotion(&plain).map(|range| plain[range].to_string());
    let address = address.unwrap_or_default();
    let site = host(&address).to_string();
    let headline = headline(&plain).unwrap_or_default();
    let mut text = match changes.text_formatting {
        true => tidied(&body, promotion.as_deref()),
        false => plain,
    };
    if !changes.hyperlink_formatting && !line.is_empty() {
        text = format!("{text}\n{line}");
    }
    let only = |on: bool, words: String| if on { words } else { String::new() };
    let opens = changes.tap_target_title && !headline.is_empty() && !site.is_empty();
    ChangedOffer {
        picture: offer.header.file().cloned(),
        tag: only(changes.promotion_tag, promotion.unwrap_or_default()),
        opens: opens.then(|| (headline.clone(), site.clone())),
        headline: only(changes.headline_extraction, headline),
        text,
        link: only(changes.hyperlink_formatting, line.replace(&address, &site)),
        button: button.map(|button| button.text.clone()).unwrap_or_default(),
    }
}

/// The sentence with the first web address in the words, and that address.
fn with_address(text: &str) -> Option<(Range<usize>, String)> {
    let starts = ["https://", "http://"].map(|start| text.find(start));
    let at = starts.into_iter().flatten().min()?;
    let rest = &text[at..];
    let word = &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())];
    let address = word.trim_end_matches(['.', ',', '!', ')']);
    let line = text[..at].rfind('\n').map_or(0, |end| end + 1);
    let start = text[line..at]
        .rfind(". ")
        .map_or(line, |end| line + end + 1);
    Some((start..at + address.len(), address.to_string()))
}

/// The website an address leads to.
fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host)
}

/// Where the words name how much less something costs, such as "10% off".
fn promotion(text: &str) -> Option<Range<usize>> {
    let sign = text.find('%')?;
    let number = text[..sign].trim_end();
    let letters = number.chars().rev();
    let digits =
        letters.take_while(|letter| letter.is_ascii_digit() || matches!(letter, '.' | ','));
    let start = number.len() - digits.count();
    let end = sign + 1;
    // In English one more word belongs to it.
    let off = text[end..].strip_prefix(" off");
    let off = off.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric));
    let found = text[start..].starts_with(|letter: char| letter.is_ascii_digit());
    found.then_some(start..if off { end + 4 } else { end })
}

/// The words of an offer that say the most: from the promotion on, or else its first sentence.
fn headline(text: &str) -> Option<String> {
    let ends = |rest: &str| rest.find(['.', '!', '?', '\n']).unwrap_or(rest.len());
    let Some(promotion) = promotion(text) else {
        let first = text
            .lines()
            .map(str::trim)
            .find(|line| !line.ends_with(','))?;
        let first = first[..ends(first)].trim();
        let fits = !first.is_empty() && first.chars().count() <= LONGEST_HEADLINE;
        return fits.then(|| first.to_string());
    };
    let (found, behind) = (&text[promotion.clone()], &text[promotion.end..]);
    let behind = behind[..ends(behind)].trim_end();
    if found.chars().count() + behind.chars().count() <= LONGEST_HEADLINE {
        return Some(format!("{found}{behind}"));
    }
    let behind: Vec<&str> = behind.split_whitespace().take(WORDS_BEHIND).collect();
    Some(format!("{found} {}", behind.join(" ")))
}

/// The words without needless spaces and empty lines, and with the promotion in bold.
fn tidied(text: &str, promotion: Option<&str>) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let needless = words.is_empty() && lines.last().is_none_or(String::is_empty);
        if !needless {
            lines.push(words.join(" "));
        }
    }
    let text = lines.join("\n");
    match promotion.and_then(|promotion| Some((promotion, text.find(promotion)?))) {
        Some((promotion, at)) if !text[..at].ends_with('*') => {
            text.replacen(promotion, &format!("*{promotion}*"), 1)
        }
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(body: &str) -> SentTemplate {
        SentTemplate {
            body: body.to_string(),
            ..SentTemplate::default()
        }
    }

    const ALL: OfferChanges = OfferChanges {
        image_filtering: true,
        headline_extraction: true,
        tap_target_title: true,
        text_formatting: true,
        promotion_tag: true,
        hyperlink_formatting: true,
    };

    #[test]
    fn the_promotion_is_found_in_the_words() {
        let sent = offer("Hi,\n\n\nget  *10% off* your new chair when you come by soon. Bye.");
        let all = changed(&sent, Some("shop.example"), ALL);
        assert_eq!(
            (&*all.tag, &*all.headline),
            ("10% off", "10% off your new chair")
        );
        assert_eq!(all.link, "shop.example");
        assert!(all.text.starts_with("Hi,\n\nget *10% off* your"));
        let none = changed(&sent, Some("shop.example"), OfferChanges::default());
        assert!(none.tag.is_empty() && none.headline.is_empty() && none.opens.is_none());
        assert!(none.text.ends_with("Bye.\nhttps://shop.example"));
    }

    #[test]
    fn an_offer_without_a_promotion_keeps_its_first_sentence() {
        let sent = offer("Hi,\nour summer books are here. See https://www.shop.example/summer");
        let all = changed(&sent, None, ALL);
        assert_eq!(
            (&*all.text, &*all.link),
            ("Hi,\nour summer books are here.", "See shop.example")
        );
        assert_eq!(
            (&*all.tag, &*all.headline),
            ("", "our summer books are here")
        );
        assert_eq!(
            all.opens.map(|(_, site)| site).as_deref(),
            Some("shop.example")
        );
        assert_eq!(headline("100 %"), Some("100 %".to_string()));
        assert_eq!(headline("% only"), Some("% only".to_string()));
    }
}
