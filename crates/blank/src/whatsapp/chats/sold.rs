//! What a message shows of the catalog.

use crate::whatsapp::parts::amount::count;

/// How many products there are.
pub fn products(many: usize) -> String {
    match many {
        1 => "1 product".to_string(),
        many => format!("{} products", count(many as u64)),
    }
}
