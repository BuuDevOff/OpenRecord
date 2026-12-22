//! Views: the shell and one module per tab.

mod marketplace;
mod production;
mod recovery;
mod routing_matrix;
mod settings;
mod shell;
mod title_bar;
mod update;

pub use production::ProductionView;
pub use routing_matrix::RoutingMatrixView;
pub use settings::SettingsView;

pub use shell::{Shell, Tab};
