//! Where Meta can keep the messages of a number.

use crate::country_name;

/// The names of the two choices that are no country.
pub const META_DECIDES: &str = "Where Meta decides";
pub const ONE_HOUR: &str = "Delete after 1 hour";

/// The countries Meta offers, by the names people know them by.
pub const STORAGE_COUNTRIES: [&str; 14] = [
    "AU", "BH", "BR", "CA", "DE", "ID", "JP", "IN", "SG", "ZA", "KR", "CH", "AE", "GB",
];

/// The country that stands for more, and what Meta calls it.
const FOR_THE_EU: (&str, &str) = ("DE", "Germany (EU)");

/// What the choice of a country is called.
pub fn storage_country(code: &str) -> &str {
    match code {
        code if code == FOR_THE_EU.0 => FOR_THE_EU.1,
        code => country_name(code).unwrap_or(code),
    }
}
