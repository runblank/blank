//! A catalog that the business already had at Meta, when its products aren't in a list of the
//! owner's. Blank only has a copy of it then.

use std::{collections::BTreeMap, sync::Arc};

use blank_db::{Database, WhatsAppInCatalog, WhatsAppProduct};
use blank_whatsapp::catalog::{ProductAtMeta, ProductStands};

use super::pictures;
use crate::shared::Shared;

/// Takes over the products as Meta has them. Gives whether any is different, and whether Meta
/// still checks any.
pub(super) async fn take_over(
    shared: &Arc<Shared>,
    db: &Database,
    products: Vec<ProductAtMeta>,
) -> anyhow::Result<(bool, bool)> {
    let kept = db.whatsapp_in_catalog().await?.into_iter();
    let mut kept: BTreeMap<String, WhatsAppInCatalog> =
        kept.map(|kept| (kept.product.code.clone(), kept)).collect();
    let mut changed = Vec::new();
    let mut checks = false;
    for product in products {
        let before = kept.remove(&product.code);
        let known = before.as_ref().and_then(|before| before.picture.as_ref());
        let picture = match &product.picture {
            Some(address) => {
                // What follows the question mark is new each time.
                let looks = address.split('?').next().unwrap_or(address);
                pictures::of_web(shared, address, looks, known).await
            }
            None => None,
        };
        let asked_again = before.as_ref().is_some_and(|before| before.asked_again);
        let stands = match product.stands {
            Some(ProductStands::Rejected) if asked_again => ProductStands::InReview,
            stands => stands.unwrap_or(ProductStands::Shown),
        };
        checks |= stands == ProductStands::InReview;
        let (price, currency) = product
            .price
            .map(|price| (price.amount, price.currency))
            .unzip();
        let old = before.as_ref().map(|before| &before.product);
        let now = WhatsAppInCatalog {
            product: WhatsAppProduct {
                code: product.code,
                name: product.name,
                price,
                // Meta says only whether there are any.
                in_stock: (!product.in_stock).then_some(0),
                state: stands.name().to_string(),
                why: product.why.filter(|_| stands == ProductStands::Rejected),
                currency,
                about: product.about,
                picture: picture.as_ref().map(|picture| picture.file.clone()),
                meta_id: Some(product.id),
                row: None,
                state_at: old.map_or(0, |old| old.state_at),
                changed_at: old.map_or(0, |old| old.changed_at),
            },
            wanted: None,
            given: before.as_ref().is_some_and(|before| before.given),
            asked_again,
            picture,
        };
        if before.as_ref() != Some(&now) {
            changed.push(now);
        }
    }
    let gone: Vec<String> = kept.into_keys().collect();
    let differs = !changed.is_empty() || !gone.is_empty();
    if differs {
        db.whatsapp_catalog_changed(changed, gone).await?;
    }
    Ok((differs, checks))
}
