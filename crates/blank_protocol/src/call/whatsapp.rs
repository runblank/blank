//! The calls of WhatsApp. Each is answered as the person who asks: what they may not see is
//! left out, and nothing says that it is there.

use super::Method;
use crate::{
    Nothing,
    whatsapp::{Call, CallsOf, Listed, Standing, ValuesOf},
};

/// The values one column of a WhatsApp list holds, for the menu of its filter.
pub struct WhatsAppValues;

impl Method for WhatsAppValues {
    const NAME: &'static str = "whatsapp_values";
    type Params = ValuesOf;
    type Answer = crate::Values;
}

/// How WhatsApp stands: the numbers, the counts on the tabs, a ringing call and what is wrong.
pub struct WhatsAppStanding;

impl Method for WhatsAppStanding {
    const NAME: &'static str = "whatsapp_standing";
    type Params = Nothing;
    type Answer = Standing;
}

/// A part of the list of calls.
pub struct WhatsAppCalls;

impl Method for WhatsAppCalls {
    const NAME: &'static str = "whatsapp_calls";
    type Params = CallsOf;
    type Answer = Listed<Call>;
}
