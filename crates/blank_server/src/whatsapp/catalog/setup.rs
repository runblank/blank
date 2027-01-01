//! How the catalog is set up, as it is kept with the account.

use blank_db::{
    Database, StoredObject, WhatsAppAccount, WhatsAppBy, WhatsAppProductColumns,
    WhatsAppProductList,
};
use blank_protocol::whatsapp::ProductColumns;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Which list the products come from and where the orders go.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Setup {
    /// Meta's id of the catalog, and its name there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) name: Option<String>,
    /// A catalog Blank made at Meta that the account doesn't have yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) made: Option<String>,
    /// The id of the list. Missing when the products are only at Meta.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) list: Option<String>,
    pub(super) columns: ProductColumns,
    /// The id of the list orders are saved in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) orders_go_to: Option<String>,
    /// The column of its table that says what was ordered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) products_in: Option<String>,
}

impl Setup {
    /// Nothing while nobody has set the catalog up.
    pub(super) fn of(account: &WhatsAppAccount) -> Option<Setup> {
        let kept = Value::Object(account.catalog.as_ref()?.0.clone());
        let setup = Setup::deserialize(kept).ok()?;
        (setup.list.is_some() || setup.name.is_some()).then_some(setup)
    }

    pub(super) fn kept(&self) -> anyhow::Result<StoredObject> {
        Ok(serde_json::from_value(serde_json::to_value(self)?)?)
    }
}

/// The list with the products and its columns. Nothing when one of them isn't there any more.
pub(super) async fn list_of(
    db: &Database,
    setup: &Setup,
) -> anyhow::Result<Option<(WhatsAppProductList, WhatsAppProductColumns)>> {
    let Some(named) = &setup.list else {
        return Ok(None);
    };
    let list = db.whatsapp_product_list(Some(named), named).await?;
    Ok(list.and_then(|list| {
        let column = |called: &Option<String>| Some(list.column(called.as_deref()?)?.to_string());
        let gone = |called: &Option<String>| called.is_some() && column(called).is_none();
        let ProductColumns {
            name,
            price,
            picture,
            code,
            description,
            in_stock,
        } = &setup.columns;
        if [code, description, in_stock].into_iter().any(gone) {
            return None;
        }
        let columns = WhatsAppProductColumns {
            name: column(name)?,
            price: column(price)?,
            picture: column(picture)?,
            code: column(code),
            about: column(description),
            stock: column(in_stock),
        };
        Some((list, columns))
    }))
}

/// The account with the catalog, and how that is set up.
pub(super) async fn read(db: &Database) -> anyhow::Result<Option<(WhatsAppAccount, Setup)>> {
    let account = db.whatsapp_account(WhatsAppBy::Blank).await?;
    Ok(account.and_then(|account| {
        let setup = Setup::of(&account)?;
        Some((account, setup))
    }))
}

/// Changes how the catalog is set up, as Blank itself.
pub(super) async fn change(
    db: &Database,
    account: &str,
    change: impl FnOnce(&mut Setup) + Send + 'static,
) -> anyhow::Result<()> {
    let by = WhatsAppBy::Blank;
    let changed = db.change_whatsapp_row::<WhatsAppAccount>(by, &[account], move |account| {
        if let Some(mut setup) = Setup::of(account) {
            change(&mut setup);
            account.catalog = setup.kept().ok().or(account.catalog.take());
        }
    });
    changed.await?;
    Ok(())
}
