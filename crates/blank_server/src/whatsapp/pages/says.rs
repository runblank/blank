//! What a web page says of itself at its top: its title, a few words and a picture. All of it is
//! only text here, however the page wrote it.

use blank_mail::html_to_text;
use blank_whatsapp::rules::address::LONGEST_ADDRESS;

/// The most letters that are kept of a title and of the words under it.
const LONGEST_TITLE: usize = 120;
const LONGEST_TEXT: usize = 240;

/// The most letters that are looked at for that. Some pages put a whole article there.
const MOST_LOOKED_AT: usize = 4000;

/// What a page says of itself.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Says {
    pub(super) title: String,
    pub(super) text: String,
    /// The address of its picture, as it stands in the page.
    pub(super) picture: Option<String>,
}

/// Reads the top of a page. Nothing when it has no title.
pub(super) fn read(page: &str) -> Option<Says> {
    // Tags can be written in large letters. The places in it are the same.
    let small = page.to_ascii_lowercase();
    let (mut title, mut text, mut picture, mut own) = (None, None, None, None);
    let mut at = 0;
    while let Some(next) = small[at..].find('<') {
        at += next + 1;
        if small[at..].starts_with("!--") {
            let Some(end) = small[at..].find("-->") else {
                break;
            };
            at += end;
            continue;
        }
        let Some(end) = end_of_tag(&small[at..]) else {
            break;
        };
        let tag = at..at + end;
        at = tag.end + 1;
        let name = small[tag.clone()].split(|letter: char| !letter.is_ascii_alphanumeric());
        let name = name.into_iter().next().unwrap_or_default();
        match name {
            "meta" => {
                let Some((of, holds)) = meta(&page[tag]) else {
                    continue;
                };
                let place = match of.as_str() {
                    "og:title" => &mut title,
                    "og:description" => &mut text,
                    "og:image" | "og:image:url" => &mut picture,
                    _ => continue,
                };
                if place.is_none() {
                    *place = Some(holds).filter(|holds| !holds.trim().is_empty());
                }
            }
            "title" | "script" | "style" => {
                // What stands in these is no part of the page.
                let Some(end) = small[at..].find(&format!("</{name}")) else {
                    break;
                };
                if name == "title" && own.is_none() {
                    own = Some(&page[at..at + end]);
                }
                at += end;
            }
            // Pictures in the page have titles too.
            "body" => own = own.or(Some("")),
            _ => {}
        }
    }
    let title = title.map(|title| plain(&title, LONGEST_TITLE));
    let title = title.filter(|title| !title.is_empty());
    let title = title.unwrap_or_else(|| plain(own.unwrap_or_default(), LONGEST_TITLE));
    (!title.is_empty()).then(|| Says {
        title,
        text: plain(&text.unwrap_or_default(), LONGEST_TEXT),
        picture: picture
            .map(|picture| plain(&picture, MOST_LOOKED_AT))
            .filter(|picture| (1..=LONGEST_ADDRESS).contains(&picture.len())),
    })
}

/// Where a tag ends: at the first `>` that isn't in quotes, or at the first one of all when a
/// quote is never closed.
fn end_of_tag(rest: &str) -> Option<usize> {
    let mut quote = None;
    for (at, byte) in rest.bytes().enumerate() {
        match (quote, byte) {
            (None, b'>') => return Some(at),
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(open), byte) if open == byte => quote = None,
            _ => {}
        }
    }
    rest.find('>')
}

/// What a `meta` tag is about, in small letters, and what it holds.
fn meta(tag: &str) -> Option<(String, String)> {
    let (mut of, mut holds) = (None, None);
    let mut rest = tag.trim_start_matches(|letter: char| letter.is_ascii_alphanumeric());
    loop {
        rest = rest.trim_start_matches(|letter: char| letter.is_whitespace() || letter == '/');
        let end = rest.find(|letter: char| letter.is_whitespace() || letter == '=');
        let Some(end) = end.filter(|_| !rest.is_empty()) else {
            break;
        };
        let (name, after) = rest.split_at(end);
        let Some(after) = after.trim_start().strip_prefix('=') else {
            rest = after;
            continue;
        };
        let after = after.trim_start();
        let quote = after.chars().next().filter(|first| "\"'".contains(*first));
        let (value, after) = match quote {
            Some(quote) => after[1..].split_once(quote)?,
            None => after.split_at(after.find(char::is_whitespace).unwrap_or(after.len())),
        };
        match name.to_ascii_lowercase().as_str() {
            "property" | "name" if of.is_none() => of = Some(value.trim().to_ascii_lowercase()),
            "content" => holds = Some(value.to_string()),
            _ => {}
        }
        rest = after;
    }
    of.zip(holds)
}

/// The words without any markup, on one line and not longer than `most`. Nothing when they
/// can't be read, as on a page that is written in another way than Blank reads.
fn plain(written: &str, most: usize) -> String {
    let start = written.char_indices().nth(MOST_LOOKED_AT);
    let text = html_to_text(&written[..start.map_or(written.len(), |(at, _)| at)]);
    if text.contains(char::REPLACEMENT_CHARACTER) {
        return String::new();
    }
    // Some signs turn the words around them, so that an address reads like another one.
    let turns = |letter: &char| matches!(letter, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}');
    let text: String = text.chars().filter(|letter| !turns(letter)).collect();
    let words = text.split(|letter: char| letter.is_whitespace() || letter.is_control());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let line = words.join(" ");
    match line.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(title: &str, text: &str, picture: Option<&str>) -> Option<Says> {
        Some(Says {
            title: title.to_string(),
            text: text.to_string(),
            picture: picture.map(str::to_string),
        })
    }

    #[test]
    fn what_a_page_says_of_itself_is_read() {
        let page = r#"<!doctype html><html><head><!-- <meta property="og:title" content="Old"> -->
            <title>Home &amp; more</title><script>let a = '<meta property="og:title" content="No">';</script>
            <META content="Our &quot;white&quot; kitchens" Property='og:title'/>
            <meta property=og:description content="Made &lt;b&gt;and&lt;/b&gt;
                fitted > in your home.">
            <meta property="og:title" content="A second one">
            <meta property="og:image" content="/a.jpg?w=1&amp;h=2"></head><body>"#;
        let text = "Made <b>and</b> fitted > in your home.";
        let kitchens = says("Our \"white\" kitchens", text, Some("/a.jpg?w=1&h=2"));
        assert_eq!(read(page), kitchens);

        // Its own title stands in for the other, and nothing for the rest.
        let own =
            "<title>\n Caf&eacute;\u{202e} <b>Blue</b></title><meta name=og:title content=' '>";
        assert_eq!(read(own), says("Café Blue", "", None));
        let long = format!("<title>{}</title>", "ab ".repeat(900));
        let title = read(&long).map(|says| says.title).unwrap_or_default();
        assert_eq!(title.chars().count(), LONGEST_TITLE);
        assert!(title.ends_with('…'));

        for nothing in [
            "",
            "<",
            "<meta",
            "<title>",
            "<title></title>",
            "<title>K\u{fffd}che</title>",
            "<body><svg><title>Menu</title></svg>",
            "<meta property=\"og:title content=Broken><p>",
        ] {
            assert_eq!(read(nothing), None, "{nothing}");
        }
    }
}
