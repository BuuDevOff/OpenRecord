//! Open Record — UI layer (GPUI).
//!
//! The native application shell: the black and violet Glass UI
//! (`docs/design/visual-direction.md`), design tokens, reusable
//! components, the title bar, and the Production, Settings and
//! Marketplace tabs.
//!
//! This crate owns the GPUI event loop ([`run`]), because GPUI has to drive
//! the app. It depends on application ports and pure domain types only,
//! never on adapter crates (ADR-0002, enforced by the architecture check).
//! Nothing in the views is wired to the media pipeline yet: canvases are
//! placeholders and transport controls are disabled.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod adaptive;
mod app;
mod assets;
mod backdrop;
mod components;
mod exposure;
mod frame_wait;
mod keep_up;
mod locale;
pub mod media;
mod native;
pub mod preview_picture;
mod preview_quality;
pub mod preview_rows;
pub mod probe;
mod services;
mod startup;
#[cfg(test)]
mod test_keys;
mod theme;
mod tokens;
mod upkeep;
mod views;

pub use app::run;
pub use locale::service_sentence;
pub use media::MediaServices;
pub use native::{
    BackgroundEvent, BackgroundServices, InputNews, Notification, NotificationInbox,
    NotificationTone, SavedFile, SettingsNews, TitleNotSet, TitleProblem,
};
pub use preview_quality::PreviewQuality;
pub use services::{
    AudioServices, AutomationServices, OtherProgramServices, Persistence, ScenePersistence,
    SceneServices, UiServices, UpdateServices,
};
pub use startup::StartupServices;
pub use theme::{
    Appearance, BlurMaterial, Palette, Percent, ThemeKind, ThemeSettings, MAX_FROST_ALPHA,
    MIN_TEXT_PANEL_ALPHA,
};
pub use upkeep::UpkeepServices;
pub use views::{
    run_setup, CloseCause, FeedFactory, OnClose, ProductionView, ProjectorHost, ProjectorView,
    RoutingMatrixView, SettingsView, SetupResult, SetupSystem, SetupTask, Shell, Tab,
};
