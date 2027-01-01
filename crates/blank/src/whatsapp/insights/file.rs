//! The figures as a file for a spreadsheet: one line for each day, number and country.

use std::{fs, path::PathBuf};

use anyhow::Context as _;
use blank_protocol::{
    call,
    whatsapp::{Insights, InsightsOf},
};
use blank_whatsapp::country_name;
use gpui::{App, AppContext, Task};

use super::figure::{Figure, unit_of};
use crate::{
    new_file::dialog_folder,
    whatsapp::{Frame, InsightsPart},
};

/// Stands for a country that Meta doesn't tell.
const UNKNOWN: &str = "Unknown";

/// Asks where to save the figures of a part, and writes them there. Gives whether that worked;
/// a person who closes the dialog wanted nothing.
pub(super) fn save(frame: &Frame, part: InsightsPart, asked: InsightsOf, cx: &App) -> Task<bool> {
    let name = match part {
        InsightsPart::Messages => "whatsapp-messages.csv",
        InsightsPart::Cost => "whatsapp-cost.csv",
        InsightsPart::Calls => "whatsapp-calls.csv",
    };
    let store = frame.store();
    let read = store.and_then(|store| {
        let store = store.read(cx);
        store.whatsapp_ask::<call::WhatsAppInsights>(asked, cx)
    });
    let path = cx.prompt_for_new_path(&dialog_folder(), Some(name));
    cx.background_spawn(async move {
        let saved = async {
            let Some(path) = path.await?? else {
                return Ok(());
            };
            let insights = read.context("no workspace is open")?.await?;
            fs::write::<PathBuf, _>(path, written(part, &insights))?;
            anyhow::Ok(())
        };
        saved.await.is_ok()
    })
}

/// The lines of the file. Costs are in whole units, and stay empty when they aren't known.
fn written(part: InsightsPart, insights: &Insights) -> String {
    let figures = Figure::of_part(part);
    let unit = unit_of(&insights.currency);
    let heads = ["Date", "Number", "Country"].into_iter();
    let heads = heads.chain(figures.iter().map(|figure| figure.words()));
    let mut lines = vec![heads.collect::<Vec<_>>().join(",")];
    for row in &insights.each {
        let country = match country_name(&row.country) {
            Some(name) => name,
            None if row.country.is_empty() => UNKNOWN,
            None => &row.country,
        };
        let names = [&row.day, &row.number, country].map(cell);
        let values = figures.iter().map(|figure| {
            let value = figure.of(&row.figures, unit);
            match figure.is_cost() && insights.others_pay {
                true => String::new(),
                // Two decimals at most.
                false => ((value * 100.0).round() / 100.0).to_string(),
            }
        });
        let cells: Vec<String> = names.into_iter().chain(values).collect();
        lines.push(cells.join(","));
    }
    lines.push(String::new());
    // Without this mark Excel reads names in other letters wrong.
    format!("\u{feff}{}", lines.join("\n"))
}

/// Words as one cell of a line, in quotes when something in them would end it.
fn cell(words: &str) -> String {
    match words.contains([',', '"', '\n', '\r']) {
        true => format!("\"{}\"", words.replace('"', "\"\"")),
        false => words.to_string(),
    }
}
