//! What was sent, what it cost, and calls, added up for a screen.

use std::collections::BTreeMap;

use blank_db::{Database, WhatsAppBy, WhatsAppFigure, WhatsAppFigures, WhatsAppFiguresOf};
use blank_protocol::{
    Failure, code,
    whatsapp::{Charged, Figures, FiguresOf, FreeReplies, Insights, InsightsOf, Stretch},
};
use blank_whatsapp::{Category, Charge, Clock, Money};
use jiff::{ToSpan, civil::Date};

use super::{cost, failed, whole};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::prices::{PriceList, country},
};

/// How many replies of each number Meta gives away in a month.
const FREE_REPLIES: u64 = 1_000;

/// The figures of some time, as far as the person sees the numbers.
pub(in crate::whatsapp) async fn insights(
    shared: &Shared,
    db: &Database,
    asked: InsightsOf,
) -> Result<Insights, Failure> {
    let kept = db.whatsapp_figures_kept().await.map_err(failed)?;
    let prices = PriceList::now(shared, db).await.map_err(failed)?;
    let currency = prices.as_ref().map(|prices| prices.currency.clone());
    let currency = currency.unwrap_or_default();
    let today = Clock::of(Some(db.time_zone())).day(unix_secs() as i64);
    let first_day = kept.first_day.unwrap_or_else(|| today.clone());
    let of = WhatsAppFiguresOf {
        from: asked.from.max(first_day.clone()),
        to: asked.to.min(today.clone()),
        number: asked.number,
        by: match asked.by {
            Stretch::Day => "day",
            Stretch::Week => "week",
            Stretch::Month => "month",
        },
        countries: asked.each,
        country: asked.country,
        currency: currency.clone(),
    };
    let month = WhatsAppFiguresOf {
        from: format!("{}-01", &today[..7]),
        to: today.clone(),
        number: of.number.clone(),
        by: "month",
        ..WhatsAppFiguresOf::default()
    };
    let days = stretches(&of.from, &of.to, asked.by)?;
    let found = db.whatsapp_figures(of.clone()).await.map_err(failed)?;
    // Nobody can say what it costs when somebody else pays.
    let prices = prices.filter(|_| !kept.untold);
    let rows = with_costs(found, prices.as_ref(), of.country.as_deref());

    let mut total = Figures::default();
    let days = days.into_iter().map(|day| (day, Figures::default()));
    let mut by_day: BTreeMap<String, Figures> = days.collect();
    let (mut by_number, mut each) = (BTreeMap::new(), BTreeMap::new());
    let numbers = db.whatsapp_numbers(WhatsAppBy::Person).await;
    let numbers = numbers.map_err(failed)?.into_iter().map(|one| one.name);
    let numbers: Vec<String> = numbers
        .filter(|name| of.number.as_ref().is_none_or(|only| only == name))
        .collect();
    for row in &rows {
        add(&mut total, row);
        add(by_day.entry(row.day.clone()).or_default(), row);
        add(by_number.entry(row.number.clone()).or_default(), row);
        if asked.each {
            let of = (row.day.clone(), row.number.clone(), row.country.clone());
            add(each.entry(of).or_default(), row);
        }
    }
    let used = db.whatsapp_figures(month).await.map_err(failed)?;
    let account = db.whatsapp_account(WhatsAppBy::Person);
    let account = account.await.map_err(failed)?;
    let balance = account.filter(|account| account.pays_by.as_deref() == Some("money added"));
    let rounded = |figures| rounded(figures, &currency);
    Ok(Insights {
        total: rounded(total),
        days: by_day
            .into_iter()
            .map(|(day, of)| (day, rounded(of)))
            .collect(),
        numbers: numbers
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    rounded(by_number.remove(name).unwrap_or_default()),
                )
            })
            .collect(),
        each: each
            .into_iter()
            .map(|((day, number, country), of)| FiguresOf {
                day,
                number,
                country,
                figures: rounded(of),
            })
            .collect(),
        countries: kept.countries,
        others_pay: kept.untold,
        first_day,
        free: free_replies(&today[..7], &numbers, &used),
        balance: balance.and_then(|account| {
            Some(Money {
                amount: account.money_left?,
                currency: account.currency?,
            })
        }),
        currency: currency.clone(),
    })
}

/// The first day of every stretch from one day to another.
fn stretches(from: &str, to: &str, by: Stretch) -> Result<Vec<String>, Failure> {
    let read = |day: &str| {
        let day: Result<Date, _> = day.parse();
        day.map_err(|error| Failure::new(code::FAILED, format!("{error}")))
    };
    let (from, to) = (read(from)?, read(to)?);
    let (first, step) = match by {
        Stretch::Day => (from, 1.day()),
        Stretch::Week => {
            let since_monday = from.weekday().to_monday_zero_offset();
            (
                from.saturating_sub(i64::from(since_monday).days()),
                7.days(),
            )
        }
        Stretch::Month => (from.first_of_month(), 1.month()),
    };
    let all = first.series(step).take_while(|day| *day <= to);
    Ok(all.map(|day| day.to_string()).collect())
}

/// Everything that was counted, in ten-thousandths of the currency. What Meta hasn't counted yet
/// gets its country, which has to be the one that is asked for, and what it costs.
fn with_costs(
    found: WhatsAppFigures,
    prices: Option<&PriceList>,
    only: Option<&str>,
) -> Vec<WhatsAppFigure> {
    let mut rows = found.at_meta;
    for mut row in found.here {
        let land = country(&row.country).unwrap_or_default().to_string();
        if only.is_some_and(|only| only != land) {
            continue;
        }
        let charge = match row.what.as_str() {
            "marketing charged" => Some(Charge::Template(Category::Marketing)),
            "utility charged" => Some(Charge::Template(Category::Utility)),
            "authentication charged" => Some(Charge::Template(Category::Authentication)),
            "reply charged" => Some(Charge::Reply),
            "out" => Some(Charge::CallMinute),
            _ => None,
        };
        let each = charge
            .and_then(|charge| prices?.each(charge, &land))
            .unwrap_or_default();
        row.cost = match charge {
            // Every six seconds that begin are charged.
            Some(Charge::CallMinute) => (row.cost * each + 5) / 10,
            _ => row.count * each,
        };
        row.country = land;
        rows.push(row);
    }
    rows
}

fn add(figures: &mut Figures, row: &WhatsAppFigure) {
    let (count, more) = (whole(row.count), whole(row.more));
    match row.what.as_str() {
        "template" => {
            figures.templates += count;
            figures.delivered += more;
        }
        "reply" => {
            figures.sent_replies += count;
            figures.delivered += more;
        }
        "received" => figures.received += count,
        "in" => {
            figures.calls_in += count;
            figures.seconds_in += more;
        }
        "out" => {
            figures.calls_out += count;
            figures.seconds_out += more;
            figures.calls_cost += row.cost;
        }
        charged => {
            let (kind, how) = charged.split_once(' ').unwrap_or((charged, ""));
            let kind = match kind {
                "marketing" => &mut figures.marketing,
                "utility" => &mut figures.utility,
                "authentication" => &mut figures.authentication,
                _ => &mut figures.replies,
            };
            match how {
                "free" => kind.free += count,
                _ => kind.charged += count,
            }
            kind.cost += row.cost;
        }
    }
}

/// The costs in the smallest unit. They are rounded only once all are added up.
fn rounded(mut figures: Figures, currency: &str) -> Figures {
    let round = |amount: &mut i64| *amount = cost(*amount, currency).amount;
    let kinds: [&mut Charged; 4] = [
        &mut figures.marketing,
        &mut figures.utility,
        &mut figures.authentication,
        &mut figures.replies,
    ];
    kinds.into_iter().for_each(|kind| round(&mut kind.cost));
    round(&mut figures.calls_cost);
    figures
}

/// How many free replies each number has used this month. What was free after an ad doesn't
/// count.
fn free_replies(month: &str, numbers: &[String], found: &WhatsAppFigures) -> FreeReplies {
    let used = |name: &String| {
        let rows = found.at_meta.iter().chain(&found.here);
        let free = rows.filter(|row| row.number == *name && row.what == "reply free");
        let used = free.map(|row| whole(row.count - row.more)).sum::<u64>();
        (name.clone(), used.min(FREE_REPLIES))
    };
    FreeReplies {
        month: month.to_string(),
        of: FREE_REPLIES,
        used: numbers.iter().map(used).collect(),
    }
}
