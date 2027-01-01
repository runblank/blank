//! Everything on the page is saved as soon as it is changed, one part after the other.

use blank_whatsapp::{SetCalls, rules::numbers::check_calls};
use gpui::Context;

use super::{
    CallSettings,
    draft::{Draft, Part},
};
use crate::whatsapp::settings::doing::run;

impl CallSettings {
    /// Changes one part of what stands on the page, and saves it.
    pub(super) fn change(
        &mut self,
        part: Part,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Draft),
    ) {
        if let Some(draft) = &mut self.draft {
            change(draft);
        }
        self.refused.retain(|(about, _)| *about != part);
        self.save(cx);
        cx.notify();
    }

    /// The parts that differ from what the number has and that nothing is wrong with.
    fn due(&self) -> Vec<(Part, SetCalls)> {
        let (Some(draft), Some(found)) = (&self.draft, &self.found) else {
            return Vec::new();
        };
        let settings = draft.settings();
        let parts = Part::ALL.into_iter().filter(|part| {
            let refused = self.refused.iter().any(|(about, _)| about == part);
            !refused && !part.same(&settings, &found.calls)
        });
        let sets = parts.map(|part| (part, part.set(&self.number, &settings)));
        sets.filter(|(_, set)| check_calls(set).is_empty())
            .collect()
    }

    /// Saves the next part. The others follow when that is done.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some((part, set)) = self.due().into_iter().next() else {
            if std::mem::take(&mut self.behind) {
                self.read(cx);
            }
            return;
        };
        let Some(sent) = self.draft.as_ref().map(Draft::settings) else {
            return;
        };
        self.saving = true;
        // What is being read could be from before it.
        self.behind |= self.reading.take().is_some();
        run::<SetCalls, _>(&self.frame, &set, cx, move |this, refused, cx| {
            this.saving = false;
            if let Some(found) = &mut this.found {
                match refused.into_iter().next() {
                    None => part.put(&sent, &mut found.calls),
                    Some(refused) => {
                        if let Some(draft) = &mut this.draft {
                            draft.take(part, &found.calls);
                        }
                        this.refused.push((part, refused));
                    }
                }
            }
            this.save(cx);
            cx.notify();
        });
    }
}
