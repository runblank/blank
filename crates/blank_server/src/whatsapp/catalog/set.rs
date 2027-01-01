//! What a person or an agent sets for the catalog: where the products come from, where the
//! orders go, and what each number shows.

use std::collections::HashSet;

use blank_db::{
    WhatsAppAccount, WhatsAppBy, WhatsAppNumber, WhatsAppProductColumns, WhatsAppProductList,
};
use blank_protocol::whatsapp::{Part, ProductColumns};
use blank_whatsapp::{
    CatalogColumns, CatalogStands, Refusal, SetCatalog,
    refusals::selling::details_first,
    rules::selling::{check_columns, check_details},
};
use reqwest::Method;
use serde_json::json;

use super::{
    at_meta, details, keeping,
    list::{self, Products},
    orders, parts,
    setup::Setup,
};
use crate::whatsapp::{
    files::wont_work,
    functions::{Answer, By, Came, Step, Work, broke, not_allowed, nothing_stops},
    may,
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
    let numbers = work.db.whatsapp_numbers(WhatsAppBy::Person).await;
    let numbers = numbers.map_err(broke)?;
    let mut wrong = Vec::new();
    let chosen = chosen(work, &with, &mut wrong).await.map_err(broke)?;
    wrong.extend(check_numbers(&with, &account, &numbers));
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

    let shown = shown(work, &with, &numbers).await?;
    keep(work, &account, chosen, products).await?;
    for (number, shows, cart) in shown {
        show(work, &account, number, shows, cart).await?;
    }
    orders::has_column(&work.shared, &work.db)
        .await
        .map_err(broke)?;
    work.shared.whatsapp.catalog.ask_soon();
    let parts = [Part::Catalog, Part::Number, Part::Standing];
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
        let fits = match &list {
            Some(list) if Some(&list.id) == of_products => false,
            Some(list) => work.db.whatsapp_takes_orders(&list.id).await?,
            None => false,
        };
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

/// What is wrong with the numbers that are to show the catalog.
fn check_numbers(
    with: &SetCatalog,
    account: &WhatsAppAccount,
    numbers: &[WhatsAppNumber],
) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    for (field, named) in [("show_on", &with.show_on), ("cart_on", &with.cart_on)] {
        let unknown = named.iter().flatten();
        let unknown = unknown.filter(|name| !numbers.iter().any(|number| number.name == **name));
        wrong.extend(unknown.map(|name| wont_work(field, name)));
    }
    let shows = |number: &&WhatsAppNumber| match &with.show_on {
        Some(on) => on.contains(&number.name),
        None => number.show_catalog,
    };
    let has_details = || {
        let known = details::known(account);
        known.is_some_and(|details| check_details(&details).is_empty())
    };
    let mut shown = numbers.iter().filter(shows);
    if shown.any(details::needs_details) && !has_details() {
        wrong.push(details_first());
    }
    wrong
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
        if setup.orders_go_to != chosen.orders {
            setup.products_in = None;
        }
        setup.orders_go_to = chosen.orders;
        row.catalog = setup.kept().ok().or(row.catalog.take());
    };
    let by = WhatsAppBy::Person;
    let changed = db.change_whatsapp_row::<WhatsAppAccount>(by, &[&account.id], set);
    let changed = changed.await.map_err(broke)?.ok_or_else(not_allowed)?;
    let setup = Setup::of(&changed).unwrap_or_default();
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
    let by = WhatsAppBy::Blank;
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

/// What each number is to show of the catalog, and whether it takes a cart. One that stays as it
/// is needs no right, and then Meta isn't told of it either.
async fn shown<'a>(
    work: &Work,
    with: &SetCatalog,
    numbers: &'a [WhatsAppNumber],
) -> Result<Vec<(&'a WhatsAppNumber, bool, bool)>, Vec<Refusal>> {
    let mut shown = Vec::new();
    for number in numbers.iter().filter(|one| one.state != "disconnected") {
        let on = |named: &Option<Vec<String>>| Some(named.as_ref()?.contains(&number.name));
        let shows = on(&with.show_on);
        let cart = on(&with.cart_on).or(shows);
        if shows.is_none() && cart.is_none() {
            continue;
        }
        let shows = shows.unwrap_or(number.show_catalog);
        let cart = cart.unwrap_or(number.show_cart);
        let keep = move |row: &mut WhatsAppNumber| keeping::shows(row, shows, cart);
        match may::change(&work.db, &[&number.name], keep).await {
            Ok(()) => shown.push((number, shows, cart)),
            Err(_) if (shows, cart) == (number.show_catalog, number.show_cart) => {}
            Err(no) => return Err(no),
        }
    }
    Ok(shown)
}

/// Tells Meta what one number shows of the catalog, and keeps it.
async fn show(
    work: &Work,
    account: &WhatsAppAccount,
    number: &WhatsAppNumber,
    shows: bool,
    cart: bool,
) -> Result<(), Vec<Refusal>> {
    let Some(id) = &number.meta_id else {
        return Ok(());
    };
    let told = async {
        let meta = Meta::of(&work.shared, &account.id)?;
        let path = format!("{id}/whatsapp_commerce_settings");
        let with = json!({ "is_catalog_visible": shows, "is_cart_enabled": cart });
        meta.ask(Method::POST, &path, &with).await
    };
    told.await.map_err(|no| vec![no.refusal()])?;
    let keep = move |row: &mut WhatsAppNumber| keeping::shows(row, shows, cart);
    let kept = work
        .db
        .change_whatsapp_row(WhatsAppBy::Blank, &[&number.name], keep);
    kept.await.map(drop).map_err(broke)
}
