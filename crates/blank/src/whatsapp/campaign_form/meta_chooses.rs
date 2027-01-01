//! Who of the audience gets it: everyone, or those that Meta chooses within a budget.

use blank_theme::ActiveTheme;
use blank_ui::icons;
use blank_whatsapp::{BudgetIs, Money, Refusal};
use gpui::{AnyElement, App, Context, Div, FontWeight, Window, div, prelude::*, px};

use super::{
    CampaignForm,
    by_meta::{BUDGET, LOOKS_FOR, OF_AUDIENCE, STARTS, STOPS, first_begin},
    meta_fields::{MetaFields, Shown},
    people_words::people,
    value_field::FIELD,
    values::day_and_time,
};
use crate::{
    cloud_time::{LocalDay, day_number},
    whatsapp::{
        offers::price_fields::written,
        parts::{
            FieldLook, FormCell, Notice, NoticeSign,
            amount::{count, money, rough_cost, sign},
            form_frame, form_section,
            moment_fields::MomentFields,
            short_date,
        },
    },
};

/// From this share of what everybody costs on, a budget is enough for everybody.
const ENOUGH: f64 = 0.99;

impl CampaignForm {
    /// The sections for who gets an offer, as far as there is something to choose.
    pub fn who_gets_it(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Div> {
        self.read_offers(cx);
        let by_meta = self.meta_chooses();
        let can_choose = by_meta || (self.is_offer() && self.by_meta.chooses);
        let has_price = !by_meta && self.is_offer() && self.template_price().is_some();
        if !can_choose && !has_price {
            return Vec::new();
        }
        let wrong = self.wrong_by_meta();
        let wrong_price = self.wrong_price();
        self.show_meta_fields((&wrong, wrong_price.is_some()), window, cx);
        let Some(fields) = &self.by_meta.fields else {
            return Vec::new();
        };
        let who = can_choose.then(|| FormCell::new("Who gets it").child(fields.who.clone()));
        let price = has_price.then(|| {
            let cell = FormCell::new("Highest price").mistakes(&wrong_price);
            cell.child(fields.price.clone())
        });
        let mut sections = vec![form_section(false, cx).children(who).children(price)];
        sections.extend(by_meta.then(|| self.what_meta_knows(fields, &wrong, cx)));
        sections
    }

    fn show_meta_fields(
        &mut self,
        (wrong, bad_price): (&[Refusal], bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has = |name: &str| wrong.iter().any(|one| one.at.as_deref() == Some(name));
        let earlier = self.by_meta.earlier.iter().map(|line| line.name.clone());
        let shown = Shown {
            chooses: self.written.meta_chooses.as_ref(),
            earlier: earlier.collect(),
            price: self.price_text(),
            budget: self.budget_text(),
            sign: sign(self.currency()),
            submitted: self.by_meta.submitted.is_some(),
            live: self.by_meta.is_live(),
            bad: [bad_price, has(BUDGET)],
        };
        let fields = self.by_meta.fields.take();
        let mut fields = fields.unwrap_or_else(|| MetaFields::new(window, cx));
        fields.show(&shown, cx);
        self.by_meta.fields = Some(fields);
    }

    /// The goal, the people to leave out, the budget, and from when to when it runs.
    fn what_meta_knows(
        &self,
        fields: &MetaFields,
        wrong: &[Refusal],
        cx: &mut Context<Self>,
    ) -> Div {
        let of = |name: &'static str| {
            let of = move |refusal: &&Refusal| refusal.at.as_deref() == Some(name);
            wrong.iter().filter(of)
        };
        let goal = FormCell::new("Meta looks for")
            .mistakes(of(LOOKS_FOR))
            .child(fields.looks_for.clone());
        let out = FormCell::new("Leave out people from").child(fields.leave_out.clone());
        let budget = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_none()
                    .w(px(124.0))
                    .child(fields.budget_is.clone()),
            )
            .child(div().flex_none().w(px(150.0)).child(fields.budget.clone()))
            .child(self.what_it_is_enough_for(cx));
        let budget = FormCell::new("Budget")
            .columns(4)
            .mistakes(of(BUDGET))
            .child(budget);
        let bad = |name| of(name).next().is_some();
        let starts = (self.goes_out.day, self.goes_out.time.as_str());
        let starts = run_field("starts-on", &fields.starts, starts, bad(STARTS), cx);
        let starts = FormCell::new("Starts").mistakes(of(STARTS)).child(starts);
        let chooses = self.written.meta_chooses.as_ref();
        let ends = chooses.and_then(|chooses| chooses.ends.as_deref());
        let ends = match ends.and_then(day_and_time) {
            Some(ends) => run_field("ends-on", &fields.ends, ends, bad(STOPS), cx),
            None => side_by_side(no_end(cx), None),
        };
        let each_day = chooses.is_some_and(|chooses| chooses.budget_is == BudgetIs::EachDay);
        let open = each_day.then(|| div().flex().mt(px(6.0)).child(fields.open_end.clone()));
        let ends = div().child(ends).children(open);
        form_section(false, cx)
            .child(goal)
            .child(out)
            .child(budget)
            .child(starts)
            .child(FormCell::new("Ends").mistakes(of(STOPS)).child(ends))
    }

    /// What is said beside the budget: how many people it is enough for, or what all of them
    /// cost.
    fn what_it_is_enough_for(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let note = div()
            .flex()
            .flex_1()
            .min_w_0()
            .pl(px(6.0))
            .text_color(colors.soft);
        let all = self.to_choose_from();
        let chooses = self.written.meta_chooses.as_ref();
        let chooses = chooses.filter(|_| all > 0 && self.written.template.is_some());
        let Some((chooses, each)) = chooses.zip(self.each_costs()) else {
            return note;
        };
        let currency = self.currency().to_string();
        let unit = Money::of(1.0, &currency).map_or(100, |unit| unit.amount.max(1)) as f64;
        let cost = all as f64 * each;
        let budget = chooses.budget * unit;
        if budget <= 0.0 {
            let costs = if all == 1 { "costs" } else { "cost" };
            let about = rough_cost(cost.round() as i64, &currency);
            let words = format!("{} {costs} about {about}.", people(all));
            let whole = (cost / unit).ceil() * unit;
            let take = plain_amount(whole as i64, &currency);
            let take = cx.listener(move |this, _, _, cx| this.type_budget(take.clone(), cx));
            let link = div()
                .id("use-what-all-cost")
                .ml(px(5.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.wait)
                .cursor_pointer()
                .hover(|link| link.underline())
                .on_click(take)
                .child("Use this");
            return note.child(words).child(link);
        }
        if budget >= cost * ENOUGH {
            return note.child("Enough for everyone.");
        }
        let some = count((budget / each).floor() as u64);
        let a_day = match chooses.budget_is {
            BudgetIs::EachDay => " a day",
            BudgetIs::InTotal => "",
        };
        note.child(format!(
            "Enough for about {some} of {}{a_day}.",
            people(all)
        ))
    }

    /// The most one delivery may cost, as the template has it.
    fn template_price(&self) -> Option<i64> {
        let template = self.written.template.as_ref()?;
        Some(template.highest_price.as_ref()?.price)
    }

    /// What stands in the field of the highest price.
    pub fn price_text(&self) -> String {
        if let Some(typed) = &self.by_meta.price {
            return typed.clone();
        }
        let currency = self.currency();
        let own = self.written.highest_price;
        let own = own.and_then(|own| Some(Money::of(own, currency)?.amount));
        let price = own.or_else(|| self.template_price());
        price.map_or_else(String::new, |price| written(price, currency))
    }

    /// What stands in the field of the budget.
    pub fn budget_text(&self) -> String {
        if let Some(typed) = &self.by_meta.budget {
            return typed.clone();
        }
        let chooses = self.written.meta_chooses.as_ref();
        let budget = chooses.filter(|chooses| chooses.budget > 0.0);
        let budget = budget.and_then(|chooses| Money::of(chooses.budget, self.currency()));
        budget.map_or_else(String::new, |it| plain_amount(it.amount, &it.currency))
    }

    /// What is said under the audience when Meta chooses.
    pub fn under_audience(&self) -> Option<Refusal> {
        let of_audience = |refusal: &Refusal| {
            let at = refusal.at.as_deref().unwrap_or_default();
            OF_AUDIENCE.contains(&at)
        };
        self.wrong_by_meta().into_iter().find(of_audience)
    }

    /// What is said when the message may not be reviewed before the campaign begins.
    pub fn review_notice(&self) -> Option<Notice> {
        let begins = day_number(self.goes_out.day) < day_number(first_begin().day);
        let words = "Meta reviews this message once more, which can take another 6 hours. The \
                     campaign may start late.";
        let late = self.meta_chooses() && self.by_meta.submitted.is_none() && begins;
        late.then(|| Notice::new(words).sign(NoticeSign::Clock))
    }
}

/// An amount as somebody types it: with its commas, and without the sign of the currency.
fn plain_amount(smallest: i64, currency: &str) -> String {
    let written = money(smallest, currency);
    let plain = written.strip_prefix(&sign(currency)).unwrap_or(&written);
    plain.trim_start().to_string()
}

/// The fields for a day and for the time on it.
fn run_field(
    id: &'static str,
    fields: &MomentFields,
    (day, time): (LocalDay, &str),
    bad: bool,
    cx: &mut App,
) -> Div {
    let words = (short_date(day), icons::CALENDAR);
    let field = fields.day(id, words, bad, Some(day), cx);
    let time = fields.time(Some(time), cx).into_any_element();
    side_by_side(field, Some(time))
}

/// The field for the end of a campaign that goes on until somebody stops it.
fn no_end(cx: &App) -> Div {
    let look = FieldLook {
        disabled: true,
        ..FieldLook::default()
    };
    form_frame(look, false, cx)
        .h(px(FIELD))
        .px(px(9.0))
        .child("Until I stop it")
}

/// The field for a day, and the narrower one for a time.
fn side_by_side(day: Div, time: Option<AnyElement>) -> Div {
    let share = |share: f32| {
        div()
            .flex_grow(share)
            .flex_shrink(1.0)
            .flex_basis(px(0.0))
            .min_w_0()
    };
    div()
        .flex()
        .gap(px(8.0))
        .child(share(1.2).child(day))
        .child(share(1.0).children(time))
}
