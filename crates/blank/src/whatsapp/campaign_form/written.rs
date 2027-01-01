//! What somebody wrote in the form of a campaign.

use std::collections::BTreeMap;

use blank_protocol::whatsapp::{AudienceOf, TemplateOf};
use blank_whatsapp::{MetaChooses, SaveCampaign, Template, ValueFrom};

use super::{chosen::Chosen, values::first_values};

/// A campaign as it stands in the form.
#[derive(Clone, Default, PartialEq)]
pub struct Written {
    pub name: String,
    /// The name of the number it goes out from.
    pub from: String,
    pub audience: Option<Chosen>,
    pub template: Option<Template>,
    /// Where the value of each variable comes from.
    pub values: BTreeMap<String, ValueFrom>,
    /// Set when Meta chooses who gets it.
    pub meta_chooses: Option<MetaChooses>,
    pub highest_price: Option<f64>,
    /// The day and the time it goes out to everyone. Missing for now.
    pub at: Option<String>,
}

impl Written {
    /// Gives every variable the value it has until somebody says otherwise.
    pub fn guess_values(&mut self) {
        let Some(template) = &self.template else {
            return;
        };
        let columns = self.audience.as_ref();
        let columns = columns.map(|chosen| chosen.columns.clone());
        self.values = first_values(template, &columns.unwrap_or_default());
    }

    /// The function that saves it in place of the campaign that `was` there.
    pub fn save(&self, was: Option<String>) -> SaveCampaign {
        let template = self.template.as_ref();
        let audience = self.audience.as_ref();
        SaveCampaign {
            name: self.name.trim().to_string(),
            template: template.map_or_else(String::new, |template| template.name.clone()),
            from: self.from.clone(),
            audience: audience.map(Chosen::saved).unwrap_or_default(),
            values: self.values.clone(),
            meta_chooses: self.meta_chooses.clone(),
            language: template.map(|template| template.language.clone()),
            highest_price: self.highest_price,
            at: self.at.clone().filter(|_| self.meta_chooses.is_none()),
            was,
        }
    }

    /// The values that come from a column. Nobody with an empty one gets the campaign.
    pub fn from_columns(&self) -> BTreeMap<String, ValueFrom> {
        let columns = self.values.iter();
        let columns = columns.filter(|(_, from)| matches!(from, ValueFrom::Column(_)));
        columns
            .map(|(key, from)| (key.clone(), from.clone()))
            .collect()
    }

    /// Asks who gets it, and for `count` of these people after the first `from`. Nothing while
    /// nobody is chosen.
    pub fn asked(&self, page: (u64, u64)) -> Option<AudienceOf> {
        let chosen = self.audience.as_ref()?;
        let meta = self.meta_chooses.as_ref();
        Some(AudienceOf {
            // The count is too high with the people of a campaign that is left out.
            leave_out_campaign: meta.and_then(|meta| meta.leave_out_campaign.clone()),
            values: self.from_columns(),
            highest_price: self.highest_price,
            ..chosen.asked(&self.from, self.template.as_ref().map(template_of), page)
        })
    }
}

/// What the server knows a template by.
pub fn template_of(template: &Template) -> TemplateOf {
    TemplateOf {
        name: template.name.clone(),
        language: template.language.clone(),
    }
}
