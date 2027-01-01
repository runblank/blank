//! Ticking people by hand.

use blank_core::Json;
use gpui::{App, Context};

use super::people::People;
use crate::whatsapp::{campaign_form::chosen::Ticks, parts::Tick};

impl People {
    pub(super) fn tick(&self, row: usize) -> Tick {
        match self.rows.get(row) {
            Some(row) if row.left_out.is_some() => Tick::Off,
            Some(row) if self.ticks.has(&row.key) => Tick::Ticked,
            _ => Tick::Empty,
        }
    }

    pub(super) fn tick_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(row) else {
            return;
        };
        let ticked = self.ticks.has(&row.key);
        self.ticks.set(&row.key, !ticked);
        self.show_ticks(cx);
        self.read(false, cx);
    }

    /// Ticks everybody who is found, or takes their ticks away when all of them have one.
    pub(super) fn tick_all(&mut self, cx: &mut Context<Self>) {
        let ticked = self.all_tick(cx) != Tick::Ticked;
        if self.find.read(cx).words(cx).is_empty() {
            self.ticks = match ticked {
                true => Ticks::default(),
                false => Ticks::nobody(),
            };
        } else {
            for row in self.found() {
                self.ticks.set(&row, ticked);
            }
        }
        self.show_ticks(cx);
        self.read(false, cx);
    }

    /// The keys of everybody the words searched for leave.
    fn found(&self) -> Vec<Json> {
        let reach = self.reach.as_ref();
        reach.map_or_else(Vec::new, |reach| reach.all_keys.clone())
    }

    /// How the tick box over the rows stands.
    fn all_tick(&self, cx: &App) -> Tick {
        let Some(reach) = &self.reach else {
            return Tick::Empty;
        };
        let (on, off) = if self.rows.len() as u64 == reach.people.total {
            let can = self.rows.iter().filter(|row| row.left_out.is_none());
            let (on, off): (Vec<_>, Vec<_>) = can.partition(|row| self.ticks.has(&row.key));
            (on.len() as u64, off.len() as u64)
        } else if self.find.read(cx).words(cx).is_empty() {
            let on = self.summary().map_or(0, |(number, _)| number);
            let barred: u64 = reach.left_out.iter().map(|left| left.count).sum();
            (on, reach.people.total.saturating_sub(on + barred))
        } else {
            let on = reach.all_keys.iter().filter(|key| self.ticks.has(key));
            let on = on.count() as u64;
            (on, reach.people.total.saturating_sub(on))
        };
        match (on, off) {
            (0, _) => Tick::Empty,
            (_, 0) => Tick::Ticked,
            _ => Tick::Some,
        }
    }

    pub(super) fn show_ticks(&mut self, cx: &mut Context<Self>) {
        let all = self.all_tick(cx);
        self.table
            .update(cx, |table, cx| table.set_all_tick(all, cx));
        cx.notify();
    }
}
