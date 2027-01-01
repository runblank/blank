//! A place on the map, as a person gives it: a link from Google Maps, or two numbers.

pub const NOT_A_PLACE: &str =
    "Paste a link from Google Maps, or a latitude and longitude like 12.9716, 77.5946.";

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// Latitude and longitude. They are also read out of a link that holds them.
    Point(f64, f64),
    /// A link that only Google knows the place of.
    Link(String),
}

/// Reads what a person pasted. Nothing when it is no place.
pub fn read_place(text: &str) -> Option<Place> {
    let text = text.trim();
    let point = text
        .match_indices(',')
        .find_map(|(at, _)| point(&text[..at], &text[at + 1..]));
    point.or_else(|| is_maps_link(text).then(|| Place::Link(text.to_string())))
}

/// The point whose latitude ends one text and whose longitude starts the next.
fn point(before: &str, after: &str) -> Option<Place> {
    let (before, after) = (before.trim_end(), after.trim_start());
    let is_part = |letter: char| letter.is_ascii_digit() || matches!(letter, '.' | '-');
    let start = before.trim_end_matches(is_part).len();
    let end = after.len() - after.trim_start_matches(is_part).len();
    let latitude = degrees(&before[start..], 2)?;
    let longitude = degrees(&after[..end], 3)?;
    (latitude.abs() <= 90.0 && longitude.abs() <= 180.0)
        .then_some(Place::Point(latitude, longitude))
}

/// Degrees need two digits after the point, so that a price or a list isn't taken for a place.
fn degrees(text: &str, whole: usize) -> Option<f64> {
    let (before, after) = text.trim_start_matches('-').split_once('.')?;
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let fits = (1..=whole).contains(&before.len()) && after.len() >= 2;
    (fits && digits(before) && digits(after))
        .then(|| text.parse().ok())
        .flatten()
}

fn is_maps_link(text: &str) -> bool {
    let Some((host, path)) = text
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
    else {
        return false;
    };
    let host = host.strip_prefix("www.").unwrap_or(host);
    let rest = if host == "maps.app.goo.gl" || host.starts_with("maps.google.") {
        Some(path)
    } else if host == "goo.gl" || host.starts_with("google.") {
        path.strip_prefix("maps/")
    } else {
        None
    };
    rest.is_some_and(|rest| !rest.is_empty() && !rest.contains(char::is_whitespace))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_read_from_numbers_and_links() {
        let point = Some(Place::Point(12.9716, 77.5946));
        assert_eq!(read_place("12.9716, 77.5946"), point);
        assert_eq!(
            read_place("https://www.google.com/maps/@12.9716,77.5946,15z"),
            point
        );
        let link = "https://maps.app.goo.gl/Ab12";
        assert_eq!(read_place(link), Some(Place::Link(link.to_string())));
        for no_place in [
            "",
            "12 Station Road",
            "18,400.00",
            "95.00, 10.00",
            "https://a.co/maps/x",
        ] {
            assert_eq!(read_place(no_place), None, "{no_place}");
        }
    }
}
