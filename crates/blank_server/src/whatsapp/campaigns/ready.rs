//! A campaign that is about to go out: everything it is sent with, who gets it, and what
//! stands in its way.

use std::collections::BTreeMap;

use blank_db::{
    WhatsAppAudiencePage, WhatsAppBegins, WhatsAppCampaign, WhatsAppNumber, WhatsAppTemplate,
};
use blank_whatsapp::{Refusal, refusals::campaigns::template_paused};

use super::{
    audience::{Asked, Reach},
    chosen_by_meta,
    kept::Gone,
    values,
};
use crate::whatsapp::{
    files::wont_work,
    functions::{Work, broke},
    reading,
    send::{Stands, Stops},
    templates::file,
};

/// What stops a campaign as a whole at the moment `stands` is about.
pub(super) fn troubles(
    stands: &Stands,
    number: &WhatsAppNumber,
    template: &WhatsAppTemplate,
) -> Vec<(Stops, Refusal)> {
    let mut found = stands.of_number(number);
    let of_template = stands.of_template(template).into_iter();
    found.extend(of_template.map(|(stops, why)| match stops {
        Stops::TemplatePaused => (stops, template_paused(template.state_at, &stands.clock)),
        _ => (stops, why),
    }));
    found
}

/// Meta's own name for what stops it, which the campaign keeps while it stands still.
pub(super) fn called(stops: Stops) -> Option<&'static str> {
    Some(match stops {
        Stops::Locked => "WABA_DISABLED",
        Stops::Stopped => "WABA_RESTRICTED",
        Stops::NoMoney => "ACCOUNT_PREPAY_LIMIT_REACHED",
        Stops::TemplatePaused => "TEMPLATE_PAUSED",
        Stops::TemplateDisabled => "TEMPLATE_DISABLED",
        Stops::Disconnected | Stops::TemplateNotActive | Stops::FlowStopped | Stops::NoTerms => {
            return None;
        }
    })
}

pub(super) struct Ready {
    pub(super) asked: Asked,
    pub(super) reach: Reach,
    /// What stops it as a whole, and what is wrong with its values.
    pub(super) troubles: Vec<(Stops, Refusal)>,
    pub(super) wrong: Vec<Refusal>,
    pub(super) template: WhatsAppTemplate,
    texts: BTreeMap<String, String>,
}

impl Ready {
    /// Looks at a campaign that goes out at the moment `stands` is about.
    pub(super) async fn look(
        work: &Work,
        stands: &Stands,
        row: &WhatsAppCampaign,
    ) -> Result<Result<Ready, Gone>, Vec<Refusal>> {
        let (asked, template) = match Asked::of_row(&work.db, row).await.map_err(broke)? {
            Ok(found) => found,
            Err(gone) => return Ok(Err(gone)),
        };
        let page = WhatsAppAudiencePage::default();
        let reach = asked.reach(&work.shared, &work.db, page).await;
        let Some(reach) = reach.map_err(broke)? else {
            return Ok(Err(Gone::List));
        };
        let last = reach.last_day(stands.now);
        let (texts, mut wrong) = values::check(work, stands, &asked, last).await?;
        if row.meta_chooses.is_some()
            && let Some(template) = &asked.template
        {
            chosen_by_meta::without_products(&template.kind, &mut wrong);
        }
        Ok(Ok(Ready {
            troubles: troubles(stands, &asked.number, &template),
            asked,
            reach,
            wrong,
            texts,
            template,
        }))
    }

    /// Fetches the files of its template, which aren't here yet when it was made somewhere else.
    /// Gives why it can't go out when one of them can't be had.
    pub(super) async fn files(&self, work: &Work) -> anyhow::Result<Option<Refusal>> {
        let template = file::here(&work.shared, &work.db, &self.template).await?;
        let here = file::all_here(&work.shared, &template);
        Ok((!here).then(|| wont_work("template", &self.template.name)))
    }

    fn begins(self, campaign: &str) -> WhatsAppBegins {
        let (columns, exact) = self.asked.columns();
        WhatsAppBegins {
            campaign: campaign.to_string(),
            audience: self.asked.of(),
            columns,
            exact,
            texts: self.texts,
            days: self.reach.days,
            cost: self.reach.cost.as_ref().map_or(0, reading::ten_thousandths),
        }
    }

    /// Reads anew who is in a campaign that goes out already. Whoever got it stays.
    pub(super) async fn read_again(self, work: &Work, campaign: &str) -> anyhow::Result<()> {
        let mut begins = self.begins(campaign);
        // Meta chooses the day, too.
        begins.days.clear();
        work.db.read_whatsapp_campaign_again(begins).await.map(drop)
    }

    /// Lets it begin: whoever gets it is fixed from here on. It has to be scheduled. Gives
    /// whether it began now and not before.
    pub(super) async fn begin(self, work: &Work, campaign: &str) -> anyhow::Result<bool> {
        let begins = self.begins(campaign);
        Ok(work.db.begin_whatsapp_campaign(begins).await?.is_some())
    }
}
