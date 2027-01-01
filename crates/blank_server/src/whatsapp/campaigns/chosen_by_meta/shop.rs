//! The products that Meta picks for each person: a part of the catalog that it has of the
//! business.

use blank_whatsapp::{ChosenTemplate, Refusal, TemplateKind};

/// Takes the products out of what is wrong with the values, because Meta picks them.
pub(in crate::whatsapp::campaigns) fn without_products(
    kind: &TemplateKind,
    wrong: &mut Vec<Refusal>,
) {
    if let Some(picks) = ChosenTemplate::picks(kind) {
        let at = format!("values.{picks}");
        wrong.retain(|wrong| wrong.at.as_ref() != Some(&at));
    }
}
