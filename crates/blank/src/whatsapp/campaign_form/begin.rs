//! What the form begins with: a template, a campaign to change or to copy, or the people an
//! earlier one did not reach.

use std::rc::Rc;

use blank_core::Json;
use blank_protocol::{
    Nothing, call,
    whatsapp::{
        AudienceList, AudienceOf, ByName, Campaign, CampaignPeopleOf, CampaignState, ListOf,
        MOST_ROWS, TemplateOf, WhyNot,
    },
};
use blank_whatsapp::Template;
use gpui::{App, AsyncApp, Context, Entity, SharedString};

use super::{
    CampaignForm,
    audience::picked,
    by_meta::{first_begin, written_by},
    chosen::{Chosen, Narrowed, Ticks},
    columns::Columns,
    keep::TRY_AGAIN,
    merge::merge,
    send::not_sent,
    when::GoesOut,
    written::Written,
};
use crate::{
    cloud_file::now_secs,
    store::Store,
    whatsapp::{CampaignStart, chats::missed::reason},
};

/// Something the form begins with that could not be read.
struct NotRead;

/// Asks the server for one thing.
async fn ask<M: blank_protocol::Method>(
    store: &Entity<Store>,
    with: M::Params,
    cx: &mut AsyncApp,
) -> Result<M::Answer, NotRead>
where
    M::Answer: Send + 'static,
{
    let asked = cx.update(|cx| store.read(cx).whatsapp_ask::<M>(with, cx));
    asked.ok_or(NotRead)?.await.map_err(|_| NotRead)
}

/// The template as it can be sent.
async fn template(
    store: &Entity<Store>,
    of: TemplateOf,
    cx: &mut AsyncApp,
) -> Result<Option<Template>, NotRead> {
    let found = ask::<call::WhatsAppTemplate>(store, of, cx).await?;
    Ok(found.map(|found| found.template))
}

/// Who was chosen for a campaign. Nobody when its list is gone.
async fn audience(
    store: &Entity<Store>,
    of: &AudienceOf,
    cx: &mut AsyncApp,
) -> Result<Option<Chosen>, NotRead> {
    let lists = ask::<call::WhatsAppAudienceLists>(store, Nothing {}, cx).await?;
    let mut lists = lists.into_iter();
    let Some(list) = lists.find(|list| list.list == of.list) else {
        return Ok(None);
    };
    let columns = cx.update(|cx: &mut App| Columns::read(store, &list, cx));
    let columns = columns.await.ok_or(NotRead)?;
    let narrowed = of.filters.iter().filter_map(|filter| {
        let mut all = columns.all.iter();
        let column = all.find(|column| column.name == filter.column)?;
        Some(Narrowed {
            column: column.name.clone().into(),
            title: column.title.clone(),
            picked: picked(filter, column),
        })
    });
    let AudienceList { list, name, .. } = list;
    Ok(Some(Chosen {
        list,
        name: name.into(),
        narrowed: narrowed.collect(),
        columns: Rc::new(columns),
        ticks: Ticks::of(of.only.clone(), of.leave_out.clone()),
        from: None,
    }))
}

/// The phone numbers of everybody the campaign did not reach for this reason, and who didn't
/// get it since.
async fn missed(
    store: &Entity<Store>,
    campaign: &str,
    why: WhyNot,
    cx: &mut AsyncApp,
) -> Result<Vec<Json>, NotRead> {
    let mut phones = Vec::new();
    let mut from = 0;
    loop {
        let asked = CampaignPeopleOf {
            campaign: campaign.to_string(),
            why,
            list: ListOf {
                from,
                count: MOST_ROWS,
                ..ListOf::default()
            },
        };
        let found = ask::<call::WhatsAppCampaignPeople>(store, asked, cx).await?;
        let people = found.people;
        from += people.rows.len() as u64;
        if people.rows.is_empty() {
            return Ok(phones);
        }
        let waiting = people.rows.into_iter().filter(|person| !person.sent_again);
        phones.extend(waiting.filter_map(|person| person.phone).map(Json::String));
        if from >= people.total {
            return Ok(phones);
        }
    }
}

/// What a form begins with.
struct Begun {
    written: Written,
    goes_out: GoesOut,
    /// The campaign is changed and not copied, and stands like this.
    is: Option<CampaignState>,
}

impl Begun {
    /// Reads it. Nothing when it is gone.
    async fn read(
        store: &Entity<Store>,
        start: CampaignStart,
        cx: &mut AsyncApp,
    ) -> Result<Option<Self>, NotRead> {
        let (name, becomes, why) = match start {
            CampaignStart::New => return Ok(None),
            CampaignStart::Template(key) => {
                let of = TemplateOf {
                    name: key.name,
                    language: key.language,
                };
                return Ok(template(store, of, cx).await?.map(Self::with_template));
            }
            CampaignStart::Edit(name) => (name, None, None),
            CampaignStart::Copy(name) => (name, Some("copy"), None),
            CampaignStart::Again { campaign, why } => (campaign, Some("again"), Some(reason(&why))),
        };
        let asked = ByName { name };
        let Some(campaign) = ask::<call::WhatsAppCampaign>(store, asked, cx).await? else {
            return Ok(None);
        };
        let line = &campaign.line;
        let mut audience = match &campaign.audience {
            Some(saved) => audience(store, saved, cx).await?,
            None => None,
        };
        if let Some((why, chosen)) = why.zip(audience.as_mut()) {
            let only = missed(store, &line.name, why, cx).await?;
            chosen.ticks = only_these(store, chosen, &line.number, only, cx).await?;
            chosen.narrowed.clear();
            chosen.from = Some(come_from(why, &line.name));
        }
        let template = match line.template.clone() {
            Some(of) => template(store, of, cx).await?,
            None => None,
        };
        Ok(Some(Self::of(campaign, template, audience, becomes)))
    }

    fn with_template(template: Template) -> Self {
        let mut written = Written {
            template: Some(template),
            ..Written::default()
        };
        written.guess_values();
        Self {
            written,
            goes_out: GoesOut::default(),
            is: None,
        }
    }

    /// The campaign itself, or a new one that is called like it with `becomes` behind the name.
    fn of(
        campaign: Campaign,
        template: Option<Template>,
        audience: Option<Chosen>,
        becomes: Option<&str>,
    ) -> Self {
        let Campaign {
            line,
            audience: saved,
            meta_chooses,
            planned_at,
            ..
        } = campaign;
        let is = becomes.is_none().then_some(line.state);
        let name = match becomes {
            Some(words) => format!("{}, {words}", line.name),
            None => line.name,
        };
        let at = match is {
            Some(CampaignState::Scheduled) => line.at.map(GoesOut::on),
            Some(CampaignState::Draft) => planned_at.map(GoesOut::meant_for),
            _ => None,
        };
        let submitted = is.is_some_and(|is| is != CampaignState::Draft);
        let goes_out = match &meta_chooses {
            // A draft keeps the begin that somebody chose, until it has passed.
            Some(chooses) if submitted || chooses.starts > now_secs() as i64 => {
                GoesOut::on(chooses.starts)
            }
            Some(_) => first_begin(),
            None => at.unwrap_or_default(),
        };
        let at = goes_out.written().filter(|_| meta_chooses.is_none());
        let mut written = Written {
            name,
            from: line.number,
            audience,
            template,
            meta_chooses: meta_chooses.map(|chooses| written_by(&chooses, &goes_out, is.is_none())),
            highest_price: saved.as_ref().and_then(|saved| saved.highest_price),
            at,
            ..Written::default()
        };
        // Variables that nothing was said about yet have their first values.
        written.guess_values();
        let known = saved.map(|saved| saved.values).unwrap_or_default();
        for (key, from) in known {
            if let Some(value) = written.values.get_mut(&key) {
                *value = from;
            }
        }
        Self {
            written,
            goes_out,
            is,
        }
    }
}

/// Ticks those of the list of `chosen` whose phone number is one of `phones`.
async fn only_these(
    store: &Entity<Store>,
    chosen: &Chosen,
    number: &str,
    phones: Vec<Json>,
    cx: &mut AsyncApp,
) -> Result<Ticks, NotRead> {
    if phones.is_empty() {
        return Ok(Ticks::nobody());
    }
    let asked = AudienceOf {
        filters: Vec::new(),
        only: phones,
        leave_out: Vec::new(),
        all_keys: true,
        ..chosen.asked(number, None, (0, 0))
    };
    let found = ask::<call::WhatsAppAudience>(store, asked, cx).await?;
    Ok(match found.all_keys.is_empty() {
        true => Ticks::nobody(),
        false => Ticks::of(found.all_keys, Vec::new()),
    })
}

/// What is said beside the list about people who come from an earlier campaign.
fn come_from(why: WhyNot, campaign: &str) -> SharedString {
    let why = match why {
        WhyNot::HeldBack => "Held back",
        _ => "Not reached",
    };
    format!("{why} in {campaign}").into()
}

impl CampaignForm {
    /// Reads what the form begins with, again and again until it is there. What somebody does
    /// before stays.
    pub(super) fn begin(&mut self, start: CampaignStart, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        if start == CampaignStart::New {
            return;
        }
        self.beginning = Some(cx.spawn(async move |this, cx| {
            let begun = loop {
                match Begun::read(&store, start.clone(), cx).await {
                    Ok(begun) => break begun,
                    Err(NotRead) => tracing::warn!("a campaign could not be read"),
                }
                cx.background_executor().timer(TRY_AGAIN).await;
            };
            this.update(cx, |this, cx| {
                this.beginning = None;
                if let Some(begun) = begun.filter(|_| this.written == this.begun) {
                    this.show(begun, cx);
                }
            })
            .ok();
        }));
    }

    fn show(&mut self, begun: Begun, cx: &mut Context<Self>) {
        let Begun {
            mut written,
            goes_out,
            is,
        } = begun;
        if written.from.is_empty() {
            written.from.clone_from(&self.written.from);
        }
        if is.is_some() {
            if let Some(store) = self.frame.store().cloned() {
                self.refused = not_sent(&store, &written.name, cx);
            }
            self.draft.is_kept(written.save(None), written.clone());
        }
        let submitted = is.filter(|is| {
            let by_meta = written.meta_chooses.is_some();
            by_meta && *is != CampaignState::Draft
        });
        self.scheduled = is == Some(CampaignState::Scheduled) || submitted.is_some();
        self.by_meta.submitted = submitted.map(|is| (is, goes_out.clone()));
        self.goes_out = goes_out;
        self.begun = written.clone();
        self.written = written;
        self.read_reach(cx);
        cx.notify();
    }

    /// Campaigns changed in the workspace: takes over what somebody else changed in this one.
    pub(super) fn read_again(&mut self, cx: &mut Context<Self>) {
        let store = self.frame.store().cloned();
        let Some((store, name)) = store.zip(self.draft.name.clone()) else {
            return;
        };
        let kept = self.draft.kept.clone();
        self.reading_again = Some(cx.spawn(async move |this, cx| {
            let found = Begun::read(&store, CampaignStart::Edit(name), cx).await;
            this.update(cx, |this, cx| {
                this.reading_again = None;
                // Once it is kept again there is news of that too.
                let busy = this.finishing.is_some() || this.draft.is_busy();
                if let Ok(Some(found)) = found
                    && !busy
                    && this.draft.kept == kept
                {
                    this.take_over(found, cx);
                }
            })
            .ok();
        }));
    }

    /// The workspace says this now. What was changed here since then stays.
    fn take_over(&mut self, found: Begun, cx: &mut Context<Self>) {
        let Some(known) = self
            .draft
            .known
            .clone()
            .filter(|known| *known != found.written)
        else {
            return;
        };
        let begins = |written: &Written| Some(written.meta_chooses.as_ref()?.starts.clone());
        let before = self.written.clone();
        merge(&mut self.written, &known, &found.written);
        if begins(&self.written) != begins(&before) || self.written.at != before.at {
            self.goes_out = found.goes_out;
        }
        let budget = |written: &Written| Some(written.meta_chooses.as_ref()?.budget);
        if budget(&self.written) != budget(&before) {
            self.by_meta.budget = None;
        }
        if self.written.highest_price != before.highest_price {
            self.by_meta.price = None;
        }
        self.draft.kept = Some(found.written.save(None));
        self.draft.known = Some(found.written);
        if self.written.save(None) != before.save(None) {
            self.refused.clear();
        }
        self.read_reach(cx);
        cx.notify();
    }
}
