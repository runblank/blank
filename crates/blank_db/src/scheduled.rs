//! Actions with a time: rows of Today that wait for it once a person approved them, and then
//! run by themselves. Every change of where one stands is a single step that says what it must
//! find, so that nothing runs twice when two things happen at once.

/// What a row that runs says to whoever wants to change it.
pub(crate) fn runs_now(id: i64) -> String {
    format!("Row {id} is running now.")
}
