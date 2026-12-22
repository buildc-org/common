//! A plugin program writes protocol lines alone on its standard output and its own output on standard error.

mod client;
pub mod message;
pub mod options;
mod tool;

pub use client::{Error, Filled, Ui, CLEANUP, OVERRAN};
pub use tool::Runner;
