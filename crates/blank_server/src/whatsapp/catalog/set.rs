//! What a person or an agent sets for the catalog: where the products come from and where the
//! orders go.

use std::collections::HashSet;

use blank_db::{WhatsAppAccount, WhatsAppBy, WhatsAppProductColumns, WhatsAppProductList};
use blank_protocol::whatsapp::{Part, ProductColumns};
use blank_whatsapp::{
    CatalogColumns, CatalogStands, Refusal, SetCatalog, rules::selling::check_columns,
};
use serde_json::json;

use super::{
    at_meta,
    list::{self, Products},
    parts,
    setup::Setup,
};
use crate::whatsapp::{
    files::wont_work,
    functions::{Answer, By, Came, Step, Work, broke, nothing_stops},
    meta::{Meta, MetaError},
    news,
};

/// How a catalog is chosen whose products aren't in a list of the owner's. A form sends nothing
/// instead.
const AT_META: &str = "A catalog you have at Meta";

/// What is set, once everything in it was found.
#[derive(Default)]
struct Chosen {
    /// Nothing for a catalog at Meta.
    list: Option<(WhatsAppProductList, WhatsAppProductColumns)>,
    columns: ProductColumns,
    /// The id of the list for orders.
    orders: Option<String>,
}

pub(in crate::whatsapp) async fn set_catalog(
    work: &Work,
    with: SetCatalog,
    step: Step,
) -> Answer<SetCatalog> {
    let account = work.db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.map_err(broke)?;
    let account = account.ok_or_else(|| vec![MetaError::NoKey.refusal()])?;
    let mut wrong = Vec::new();
    let chosen = chosen(work, &with, &mut wrong).await.map_err(broke)?;
    let warned = nothing_stops(wrong)?;
    let products = match &chosen.list {
        Some((list, columns)) => {
            let currency = account.currency.as_deref().unwrap_or_default();
            let products = list::products(&work.db, &list.id, columns.clone(), currency).await;
            products.map_err(broke)?
        }
        None => None,
    };
    let (going, not_going) = products.as_ref().map(list::going).unwrap_or_default();
    let stands = CatalogStands { going, not_going };
    if step == Step::Check {
        return Ok((Came::Would(json!(stands)), warned));
    }

    keep(work, &account, chosen, products).await?;
    work.shared.whatsapp.catalog.ask_soon();
    let parts = [Part::Catalog, Part::Standing];
    news::changed(&work.shared, &parts, None);
    Ok((Came::Done(stands), warned))
}

/// Finds the lists and columns, which can be named in words, and says which aren't there.
async fn chosen(
    work: &Work,
    with: &SetCatalog,
    wrong: &mut Vec<Refusal>,
) -> anyhow::Result<Chosen> {
    let mut chosen = Chosen::default();
    let named = with.list.trim();
    if !named.is_empty() && named != AT_META {
        let list = work.db.whatsapp_product_list(Some(named), named).await?;
        match list {
            Some(list) => {
                let columns = columns(&list, &with.columns, wrong);
                let by_hand = work.by == By::Hand;
                let mut given = CatalogColumns {
                    name: columns.name.clone().unwrap_or_default(),
                    price: columns.price.clone().unwrap_or_default(),
                    picture: columns.picture.clone().unwrap_or_default(),
                    code: columns.code.clone().unwrap_or_default(),
                    ..CatalogColumns::default()
                };
                if !by_hand && list.has_key && with.columns.code.trim().is_empty() {
                    given.code = "key".to_string();
                }
                wrong.extend(check_columns(&given));
                let found = WhatsAppProductColumns {
                    name: given.name,
                    price: given.price,
                    picture: given.picture,
                    code: columns.code.clone(),
                    about: columns.description.clone(),
                    stock: columns.in_stock.clone(),
                };
                chosen.columns = columns;
                chosen.list = Some((list, found));
            }
            None => wrong.push(wont_work("list", named)),
        }
    }
    let orders = with
        .orders_go_to
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    if !orders.is_empty() {
        let list = work.db.whatsapp_answer_list(Some(orders), orders).await?;
        let of_products = chosen.list.as_ref().map(|(list, _)| &list.id);
        let fits = list
            .as_ref()
            .is_some_and(|list| list.takes_rows && Some(&list.id) != of_products);
        match list {
            Some(list) if fits => chosen.orders = Some(list.id),
            list => {
                let called = list.map_or(orders.to_string(), |list| list.name);
                wrong.push(wont_work("orders_go_to", &called));
            }
        }
    }
    Ok(chosen)
}

/// The columns under the names the list shows them by.
fn columns(
    list: &WhatsAppProductList,
    given: &CatalogColumns,
    wrong: &mut Vec<Refusal>,
) -> ProductColumns {
    let find = |called: &str| list.column(called).map(str::to_string);
    let mut optional = |field: &str, called: &str| {
        let found = find(called);
        if found.is_none() && !called.trim().is_empty() {
            wrong.push(wont_work(&format!("columns.{field}"), called.trim()));
        }
        found
    };
    ProductColumns {
        description: optional("description", &given.description),
        in_stock: optional("stock", &given.stock),
        name: find(&given.name),
        price: find(&given.price),
        picture: find(&given.picture),
        code: find(&given.code),
    }
}

/// Keeps where the products come from, and sees that Meta has a catalog for them.
async fn keep(
    work: &Work,
    account: &WhatsAppAccount,
    chosen: Chosen,
    products: Option<Products>,
) -> Result<(), Vec<Refusal>> {
    let _alone = work.shared.whatsapp.catalog.alone.lock().await;
    let db = &work.db;
    let meta = Meta::of(&work.shared, &account.id).map_err(|no| vec![no.refusal()])?;
    let before = Setup::of(account);
    let at_meta = match &chosen.list {
        Some(_) => None,
        None => Some(there_already(&meta, account).await?),
    };
    let moves = before
        .as_ref()
        .is_none_or(|before| before.list.is_some() != chosen.list.is_some());
    let list = chosen.list.map(|(list, _)| list.id);
    let catalog = account.catalog.clone();
    let set = move |row: &mut WhatsAppAccount| {
        let mut setup = Setup::of(row).unwrap_or_default();
        if moves {
            setup.id = None;
        }
        setup.name = None;
        if let Some((id, name)) = at_meta {
            (setup.id, setup.name) = (Some(id), Some(name));
        }
        setup.list = list;
        setup.columns = chosen.columns;
        setup.orders_go_to = chosen.orders;
        row.catalog = setup.kept().ok().or(row.catalog.take());
    };
    let by = WhatsAppBy::Blank;
    let changed = db.change_whatsapp_row::<WhatsAppAccount>(by, &[&account.id], set);
    let changed = changed.await.map_err(broke)?;
    let setup = changed.as_ref().and_then(Setup::of).unwrap_or_default();
    let Some(products) = products else {
        return match moves {
            true => db.whatsapp_catalog_is_new(None).await.map_err(broke),
            false => Ok(()),
        };
    };
    let rows = products.rows.into_iter();
    let codes: HashSet<String> = rows.map(|row| row.product.code).collect();
    let ready = at_meta::catalog(db, &meta, account, &setup, &codes).await;
    let Err(why) = ready else {
        return Ok(());
    };
    // Without a catalog at Meta it stands as it did before.
    let back = db.change_whatsapp_row::<WhatsAppAccount>(by, &[&account.id], |row| {
        row.catalog = catalog;
    });
    back.await.map_err(broke)?;
    Err(why.refusals())
}

/// The catalog that the account has at Meta, and its name.
async fn there_already(
    meta: &Meta<'_>,
    account: &WhatsAppAccount,
) -> Result<(String, String), Vec<Refusal>> {
    let found = async {
        let Some(id) = parts::connected(meta, &account.id).await? else {
            return Ok(None);
        };
        let name = at_meta::name(meta, &id).await?;
        Ok(Some((id, name)))
    };
    let found: Result<_, MetaError> = found.await;
    let found = found.map_err(|no| vec![no.refusal()])?;
    found.ok_or_else(|| vec![wont_work("list", AT_META)])
}
