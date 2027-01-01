//! The catalog, payments, and what a business that sells online has to say about itself.

use blank_db::{
    Database, WhatsAppBy, WhatsAppFind, WhatsAppNumber, WhatsAppPayment, WhatsAppProduct,
    WhatsAppWith,
};
use blank_protocol::{
    Failure,
    whatsapp::{
        BusinessDetails, CatalogFrom, CatalogNumber, CatalogSetup, ListOf, Listed, PaidAgain,
        PaymentAccount, PaymentAccounts, PaymentLine, PaymentNow, PaymentState, ProductColumns,
        ProductLine, ProductState, RefundNow, RefundState,
    },
};
use blank_whatsapp::{BY_UPI, Money, OrderState, refusals::selling::REFUND_FAILED};
use serde::Deserialize;
use serde_json::Value;

use super::{failed, file_at, filled, find, list_called, listed, whole};
use crate::{
    shared::Shared,
    whatsapp::payments::{RefundStands, Refunded, Refunds},
};

/// A part of the products of the catalog.
pub(in crate::whatsapp) async fn products(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<ProductLine>, Failure> {
    let part = db.whatsapp_list::<WhatsAppProduct>((), find(asked));
    Ok(listed(part.await.map_err(failed)?, |product| ProductLine {
        price: (product.price.zip(product.currency))
            .map(|(amount, currency)| Money { amount, currency }),
        state: match product.state.as_str() {
            "shown" => ProductState::Shown,
            "in review" => ProductState::InReview,
            "rejected" => ProductState::Rejected,
            _ => ProductState::NotSent,
        },
        code: product.code,
        name: product.name,
        in_stock: product.in_stock.map(i64::from),
        why: product.why,
        picture: product.picture.as_deref().map(file_at),
        description: product.about,
        changed_at: product.changed_at,
    }))
}

/// How the catalog is set up, when it is.
pub(in crate::whatsapp) async fn setup(db: &Database) -> Result<Option<CatalogSetup>, Failure> {
    let by = WhatsAppBy::Person;
    let account = db.whatsapp_account(by).await.map_err(failed)?;
    let Some(catalog) = account.and_then(|account| account.catalog) else {
        return Ok(None);
    };
    let text = |key: &str| catalog.get(key).and_then(Value::as_str);
    let products = match (text("list"), text("name")) {
        (Some(list), _) => {
            let (list, name) = list_called(db, list).await?;
            let columns = catalog.get("columns").map(ProductColumns::deserialize);
            CatalogFrom::List {
                list,
                name,
                columns: columns.and_then(Result::ok).unwrap_or_default(),
            }
        }
        (None, Some(name)) => CatalogFrom::Meta {
            name: name.to_string(),
        },
        (None, None) => return Ok(None),
    };
    let orders_go_to = match text("orders_go_to") {
        Some(list) => Some(list_called(db, list).await?.0),
        None => None,
    };
    let mut not_sent = WhatsAppFind::default();
    not_sent.find.filters.push(blank_core::Filter {
        column: "state".to_string(),
        keep: vec!["not sent".to_string()],
        from: None,
        to: None,
    });
    let not_sent = db.whatsapp_list::<WhatsAppProduct>((), not_sent);
    let numbers = db.whatsapp_numbers(by).await.map_err(failed)?;
    Ok(Some(CatalogSetup {
        products,
        orders_go_to,
        numbers: numbers.into_iter().map(shows).collect(),
        not_sent: not_sent.await.map_err(failed)?.total,
    }))
}

fn shows(number: WhatsAppNumber) -> CatalogNumber {
    CatalogNumber {
        number: number.name,
        shows: number.show_catalog,
        cart: number.show_cart,
        address: number.catalog_link,
    }
}

/// A part of the payments that were asked for.
pub(in crate::whatsapp) async fn payments(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<PaymentLine>, Failure> {
    let part = db.whatsapp_list::<WhatsAppWith<WhatsAppPayment>>((), find(asked));
    Ok(listed(part.await.map_err(failed)?, |found| {
        let payment = found.row;
        PaymentLine {
            state: state(&payment.state),
            order: payment.order_number,
            chat: payment.chat,
            person: found.person,
            amount: Money {
                amount: payment.amount,
                currency: payment.currency,
            },
            through: payment.through.unwrap_or_default(),
            at: payment.at,
            why: payment.why,
        }
    }))
}

/// How the payments stand that these messages ask for, each with its message.
pub(super) async fn payments_of(
    db: &Database,
    chat: &str,
    messages: Vec<String>,
) -> Result<Vec<(String, PaymentNow)>, Failure> {
    let payments = db.whatsapp_payments_of(chat, messages).await;
    let payments = payments.map_err(failed)?;
    let orders = payments.iter().map(|payment| payment.order_number.clone());
    let again = match payments.is_empty() {
        true => Vec::new(),
        false => {
            let again = db.whatsapp_paid_again(chat, orders.collect());
            again.await.map_err(failed)?
        }
    };
    let now = payments.into_iter().filter_map(|payment| {
        let of_it = |paid: &&WhatsAppPayment| paid.again_for() == Some(&*payment.order_number);
        let again = again.iter().filter(of_it).map(paid_again).collect();
        let now = payment_now(&payment, again);
        Some((payment.message?, now))
    });
    Ok(now.collect())
}

fn paid_again(payment: &WhatsAppPayment) -> PaidAgain {
    PaidAgain {
        number: payment.order_number.clone(),
        at: payment.paid_at.unwrap_or(payment.state_at),
        with: payment.paid_with.clone(),
        refunds: refunds_now(payment),
    }
}

fn payment_now(payment: &WhatsAppPayment, again: Vec<PaidAgain>) -> PaymentNow {
    PaymentNow {
        state: state(&payment.state),
        at: payment.paid_at.unwrap_or(payment.state_at),
        with: payment.paid_with.clone(),
        why: payment.why.clone(),
        step: OrderState::of(&payment.step),
        refunds: refunds_now(payment),
        again,
        by_upi: payment.company.as_deref() == Some(BY_UPI),
    }
}

fn refunds_now(payment: &WhatsAppPayment) -> Vec<RefundNow> {
    let all = Refunds::of(payment);
    let tried_again = |failed: &Refunded| {
        let mut others = all.iter().filter(|other| *other != failed);
        others.any(|other| other.asked_at >= failed.at)
    };
    let shown = all
        .iter()
        .filter(|refund| !(refund.has_failed() && tried_again(refund)));
    let now = shown.map(|refund| RefundNow {
        amount: Money {
            amount: refund.amount,
            currency: payment.currency.clone(),
        },
        state: match refund.state {
            RefundStands::OnItsWay => RefundState::OnItsWay,
            RefundStands::Refunded => RefundState::Refunded,
            RefundStands::Failed => RefundState::Failed,
        },
        instant: refund.instant,
        at: refund.at,
        why: refund.has_failed().then(|| REFUND_FAILED.to_string()),
    });
    now.collect()
}

fn state(state: &str) -> PaymentState {
    match state {
        "paid" => PaymentState::Paid,
        "failed" => PaymentState::Failed,
        "not paid in time" => PaymentState::NotPaidInTime,
        "canceled" => PaymentState::Canceled,
        "refunded" => PaymentState::Refunded,
        _ => PaymentState::Waiting,
    }
}

/// The ways the business takes payments.
pub(in crate::whatsapp) async fn accounts(
    shared: &Shared,
    db: &Database,
) -> Result<PaymentAccounts, Failure> {
    let accounts = db
        .whatsapp_payment_accounts(WhatsAppBy::Person)
        .await
        .map_err(failed)?;
    let accounts: Vec<PaymentAccount> = accounts
        .into_iter()
        .map(|(account, waiting)| PaymentAccount {
            name: account.name,
            upi_id: account.address,
            service: account.through,
            active: account.state == "active",
            needs_testing: account.state == "needs testing",
            merchant_code: account.sells_code.unwrap_or_default(),
            purpose_code: account.purpose_code.unwrap_or_default(),
            waiting: whole(waiting),
        })
        .collect();
    let (terms_accepted, terms_at) = shared.whatsapp.payment_accounts.terms_accepted();
    Ok(PaymentAccounts {
        terms_accepted,
        terms_at,
        accounts,
    })
}

/// What the business says about itself, once somebody has filled it in.
pub(in crate::whatsapp) async fn details(
    db: &Database,
) -> Result<Option<BusinessDetails>, Failure> {
    let account = db.whatsapp_account(WhatsAppBy::Person);
    let account = account.await.map_err(failed)?;
    Ok(account
        .and_then(|account| account.details)
        .map(|details| filled(&details)))
}
