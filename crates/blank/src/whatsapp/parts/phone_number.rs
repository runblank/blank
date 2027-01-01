//! How a phone number is written for people.

/// The calling codes with two digits. `1` and `7` have one digit, and all others three.
const TWO_DIGITS: [&str; 44] = [
    "20", "27", "30", "31", "32", "33", "34", "36", "39", "40", "41", "43", "44", "45", "46", "47",
    "48", "49", "51", "52", "53", "54", "55", "56", "57", "58", "60", "61", "62", "63", "64", "65",
    "66", "81", "82", "84", "86", "90", "91", "92", "93", "94", "95", "98",
];

/// A phone number with spaces, such as `+91 90000 00001`. It is kept without them. What is no
/// number with its country code stays as it is.
pub fn written_phone(phone: &str) -> String {
    let digits = phone.strip_prefix('+').unwrap_or_default();
    if digits.len() < 7 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return phone.to_string();
    }
    let code = match &digits[..2] {
        one if one.starts_with(['1', '7']) => 1,
        two if TWO_DIGITS.contains(&two) => 2,
        _ => 3,
    };
    let (code, mut rest) = digits.split_at(code);
    // Eight digits are written in two halves, and ten digits too in India.
    let part = match rest.len() {
        8 => 4,
        10 if code == "91" => 5,
        _ => 3,
    };
    let mut written = format!("+{code}");
    while rest.len() > part + 1 {
        let (next, after) = rest.split_at(part);
        written = format!("{written} {next}");
        rest = after;
    }
    format!("{written} {rest}")
}

#[cfg(test)]
mod tests {
    use super::written_phone;

    #[test]
    fn a_phone_number_is_written_with_spaces() {
        let written = [
            ("+919000000001", "+91 90000 00001"),
            ("+15550100100", "+1 555 010 0100"),
            ("+971501234567", "+971 501 234 567"),
            ("+6581234567", "+65 8123 4567"),
            ("+91 90000 00001", "+91 90000 00001"),
            ("@lakeside", "@lakeside"),
        ];
        for (kept, shown) in written {
            assert_eq!(written_phone(kept), shown);
        }
    }
}
