//! Asks somebody for money in their chat: an order with its sums, which they pay there.

use std::collections::BTreeMap;

use blank_db::WhatsAppProduct;
use blank_whatsapp::{
    AskForPayment, AskedItem, Content, DeliverTo, Delivery, Money, OrderItem, Payment, Refusal,
    Sent,
    refusals::selling::product_is_gone,
    rules::selling::{check_payment, in_stock, pay_within},
};
use serde_json::json;

use super::{
    pay_to::{RUPEES, cant_pay, pay_to, used},
    products, put,
    stands::Stands,
    whom::Whom,
};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, nothing_stops},
    payments,
};

/// What the message says when nobody wrote anything.
const TEXT: &str = "Here is the amount for your order.";

/// How long an order can be paid when nobody said it, in seconds.
const ONE_DAY: i64 = 24 * 60 * 60;

/// Meta takes no order that ends within 5 minutes, and this one has to get there first.
const SHORTEST: i64 = 5 * 60 + 30;

pub(in crate::whatsapp) async fn ask_for_payment(
    work: &Work,
    with: AskForPayment,
    step: Step,
) -> Answer<AskForPayment> {
    let whom = Whom::find(work, &with.to, None).await?;
    let stands = Stands::now(work).await?;
    let mark = put::mark(&whom, &with);
    let deliver_to = with.deliver_to.map(|delivery| match delivery {
        Delivery::Line(line) => DeliverTo::of_line(&line, &whom.name()),
        Delivery::Parts(to) => to,
    });
    let with = AskForPayment {
        deliver_to: deliver_to.map(Delivery::Parts),
        ..with
    };
    let mut found = stands.in_the_way(&whom);
    found.extend(cant_pay(&whom));
    found.extend(work.shared.whatsapp.sent.knows(work, mark));
    found.extend(used(work, &with.order).await?);
    found.extend(check_payment(&with, RUPEES));
    let (payment, wrong) = order(work, with, stands.now).await?;
    let content = payment.map(|payment| Content::Payment(Box::new(payment)));
    found.extend(stands.only_a_template(&whom, &content.iter().collect::<Vec<_>>()));
    found.extend(wrong);
    let warned = nothing_stops(found)?;
    let Some(content) = content else {
        return Err(vec![Refusal::at("items", "Enter an amount.")]);
    };
    if step == Step::Check {
        let would = json!({
            "to": whom.name(),
            "number": whom.number.name,
            "messages": [content],
        });
        return Ok((Came::Would(would), warned));
    }

    work.shared.whatsapp.sent.take(work, mark)?;
    // The payment gets its row together with the message, so there is never one without the other.
    let rows = put::put(work, &whom, vec![content], |_| {}).await;
    let rows = rows.inspect_err(|_| work.shared.whatsapp.sent.forget(work, mark))?;
    let Some(first) = rows.into_iter().next() else {
        return Err(broke(anyhow::anyhow!("a message that was added")));
    };
    payments::changed(&work.shared, &first.chat);
    let (row, more) = put::stands(work, first).await?;
    let gives = Sent {
        message: row.id,
        state: row.state.unwrap_or_default(),
    };
    Ok((Came::Done(gives), warned.into_iter().chain(more).collect()))
}

/// The order as it goes out, unless it has no sum, and what the business's own records say
/// against it.
async fn order(
    work: &Work,
    with: AskForPayment,
    now: i64,
) -> Result<(Option<Payment>, Vec<Refusal>), Vec<Refusal>> {
    let mut wrong = Vec::new();
    let sums = with.sums(RUPEES);
    let total = Money {
        amount: sums.map(|sums| sums.total).unwrap_or_default(),
        currency: RUPEES.to_string(),
    };
    let (through, no_account) = pay_to(work, with.through.as_deref(), &total).await?;
    wrong.extend(no_account);
    let items = items(work, &with.items, &mut wrong).await?;
    let lasts = with
        .pay_within
        .as_deref()
        .map_or(Ok(Some(ONE_DAY)), pay_within);
    let lasts = lasts.unwrap_or_else(|refused| {
        wrong.push(refused);
        None
    });
    let deliver_to = with.deliver_to.and_then(|delivery| match delivery {
        Delivery::Parts(to) => Some(to),
        Delivery::Line(_) => None,
    });
    let payment = sums.map(|sums| Payment {
        order: with.order,
        text: match with.text.trim() {
            "" => TEXT.to_string(),
            text => text.to_string(),
        },
        footer: with.footer,
        items,
        tax: sums.tax,
        delivery: sums.delivery,
        discount: sums.discount,
        total,
        pay_before: lasts.map(|lasts| now + lasts.max(SHORTEST)),
        through,
        button: with.button.unwrap_or_default(),
        deliver_to,
    });
    Ok((payment, wrong))
}

/// The lines of the order. A product of the catalog brings its picture along.
async fn items(
    work: &Work,
    asked: &[AskedItem],
    wrong: &mut Vec<Refusal>,
) -> Result<Vec<OrderItem>, Vec<Refusal>> {
    let codes = asked.iter().filter_map(|item| item.code.clone()).collect();
    let known = products::rows(&work.db, codes).await.map_err(broke)?;
    let known = known.iter().map(|row| (row.code.as_str(), row));
    let known: BTreeMap<&str, &WhatsAppProduct> = known.collect();
    let mut items = Vec::new();
    for (place, item) in asked.iter().enumerate() {
        let row = item.code.as_deref().and_then(|code| known.get(code));
        match (&item.code, row) {
            (Some(code), None) => wrong.push(Refusal {
                at: Some(format!("items.{place}.code")),
                ..product_is_gone(code)
            }),
            (_, row) => {
                let left = row.and_then(|row| row.in_stock).map(i64::from);
                let left = left.filter(|left| item.quantity > *left as f64);
                wrong.extend(left.map(|left| in_stock(place, left)));
            }
        }
        // Without a price there is no sum either, and then no order.
        let Some(price) = Money::of(item.price, RUPEES) else {
            continue;
        };
        items.push(OrderItem {
            // Meta knows only the products that customers see.
            code: row
                .filter(|row| row.state == "shown")
                .map(|row| row.code.clone()),
            name: item.name.trim().to_string(),
            quantity: item.quantity as u32,
            price,
            picture: row.and_then(|row| products::picture(row)),
        });
    }
    Ok(items)
}
