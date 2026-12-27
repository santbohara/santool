//! Santool: an offline developer toolbox.
pub mod calc;
pub mod cli;
pub mod clip;
pub mod color;
pub mod detect;
pub mod isolation;
pub mod markdown;
pub mod picture;
pub mod preview;
pub mod settings;
pub mod tool;
pub mod tools;
pub mod ui;

pub const APP_ID: &str = "local.Santool";
pub const APP_NAME: &str = "Santool";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
