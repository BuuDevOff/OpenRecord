//! Views: the shell and one module per tab.

mod marketplace;
mod production;
mod recovery;
mod settings;
mod shell;
mod title_bar;
mod update;

pub use production::ProductionView;
pub use settings::SettingsView;

pub use shell::{Shell, Tab};
