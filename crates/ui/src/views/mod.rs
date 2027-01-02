//! Views: the shell and one module per tab.

#[cfg(test)]
pub(crate) mod a11y_audit;
#[cfg(test)]
mod accessibility_tests;
mod automation;
#[cfg(test)]
mod french_tests;
mod import_report;
mod input_sign;
mod kept;
pub(crate) mod leave_question;
pub(crate) mod library;
mod marketplace;
mod on_air_switch;
mod production;
mod projector;
mod recovery;
mod routing_matrix;
mod routing_modes;
mod safe_mode;
mod save_order;
mod screen_reader;
mod settings;
mod setup;
mod shell;
mod title_bar;
mod update;
mod update_question;
mod welcome;

pub(crate) use production::alert_phrases;
pub use production::ProductionView;
pub use projector::{CloseCause, FeedFactory, OnClose, ProjectorHost, ProjectorView};
pub use routing_matrix::RoutingMatrixView;
pub use routing_modes::RoutingModesView;
pub use settings::SettingsView;
pub use setup::{run_setup, SetupResult, SetupSystem, SetupTask};

pub(crate) use shell::as_the_system_asks;
pub use shell::{Shell, Tab};
