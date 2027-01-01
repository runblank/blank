//! The library through which an agent works in WhatsApp: three tools beside the others, for a
//! workspace that has a number and a person who may see it. They go through the functions that
//! the buttons call, and through nothing else.
#![allow(dead_code)]

mod call;
pub(super) mod files;
mod open;
pub(crate) mod today;
mod words;
