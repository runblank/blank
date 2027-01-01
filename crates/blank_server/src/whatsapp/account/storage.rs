//! Where Meta keeps the messages of a number: where it likes, in one country, or nowhere for
//! longer than an hour.

use blank_whatsapp::country_code;
use serde_json::Value;

/// What the table says when Meta keeps nothing for longer than an hour.
const NOWHERE: &str = "none";

/// Reads how it is set at Meta, as the table has it.
pub(super) fn read(said: &Value) -> Option<String> {
    match said["status"].as_str()? {
        "IN_COUNTRY_STORAGE_ENABLED" => {
            let country = said["data_localization_region"].as_str()?;
            Some(country_code(country).unwrap_or(country).to_string())
        }
        "NO_STORAGE_ENABLED" => Some(NOWHERE.to_string()),
        _ => None,
    }
}
