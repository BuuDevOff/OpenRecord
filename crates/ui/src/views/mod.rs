//! Views: the shell and one module per tab.

mod display;
mod marketplace;
mod production;
mod settings;
mod shell;

pub use production::ProductionView;
pub use settings::SettingsView;

pub use shell::{Shell, Tab};
