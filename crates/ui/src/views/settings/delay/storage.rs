//! How the delayed content is kept, on the Instant Delay page (`TASK.md`
//! 17.10b; ADR-0302): the profile, where the content waits, how much
//! memory and disk it may take, and what the delay shown above would take
//! at the most; how a lower delay is reached; and what a channel does when
//! its delayed content cannot be used.
//!
//! The policy is read and saved through the preferences port on the
//! background executor, each choice at once and each limit with Enter; a
//! limit that does not read keeps its text and says why, and nothing is
//! saved. The estimate comes from the Instant Delay the app runs
//! ([`InstantDelayControl::estimate`]), so it is the size Go Live checks,
//! not one worked out here; without one there is no estimate. The next Go
//! Live uses the policy; a stream already running keeps its storage.

use crate::views::settings::page::{section_title, settings_panel};
use std::sync::Arc;

use gpui::{
    div, prelude::*, App, Context, Div, Entity, FontWeight, Role, SharedString, Subscription,
    Toggled,
};
use openrecord_application::ports::instant_delay::InstantDelayControl;
use openrecord_application::ports::packet_store::StorageEstimate;
use openrecord_application::ports::preferences::{
    DelayFailure, DelayPolicyPreferences, DelayProfile, DelayStorageMode, PreferencesStore,
    MAX_DELAY_DISK_GIB, MAX_DELAY_MEMORY_MIB, MIN_DELAY_MEMORY_MIB,
};
use openrecord_domain::stream::delay::{DelayUnit, StreamDelay};

use super::super::page::{error_note, note, row};
use super::super::SettingsView;
use super::draft::shown;
use super::note_saved;
use crate::components::{
    choice, field, toggle, FieldMessage, FieldState, OnChange, TextInput, TextInputEvent,
    SWITCH_RADIUS,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// Room in a limit's field.
const FIELD_BYTES: usize = 16;
/// The focus handle of the profile choice.
pub(super) const PROFILE: &str = "delay-profile";
/// The focus handle of the storage choice.
pub(super) const STORAGE: &str = "delay-storage";

/// The focus handle of the choice of what a fault does.
pub(super) const FAILURE: &str = "delay-failure";
/// The focus handles of the switches for a lower delay: gradual, then
/// saving what a skip jumps over.
pub(super) const LOWERING: &str = "delay-lowering";
/// The focus handle of the performance mode's switch.
pub(super) const PERFORMANCE: &str = "delay-performance";

/// The profiles the page offers, the least work first.
const OFFERED: [(DelayProfile, Key); 3] = [
    (DelayProfile::Competitive, Key::DelayProfileCompetitive),
    (DelayProfile::Balanced, Key::DelayProfileBalanced),
    (DelayProfile::Cinematic, Key::DelayProfileCinematic),
];

/// Which limit a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Limit {
    /// The most memory, in MiB.
    Memory,
    /// The largest file, in GiB; 0 for no limit.
    Disk,
}

impl Limit {
    fn label(self) -> Key {
        match self {
            Self::Memory => Key::DelayMemoryLimitLabel,
            Self::Disk => Key::DelayDiskLimitLabel,
        }
    }

    fn help(self) -> Key {
        match self {
            Self::Memory => Key::DelayMemoryLimitHelp,
            Self::Disk => Key::DelayDiskLimitHelp,
        }
    }

    fn refusal(self) -> Key {
        match self {
            Self::Memory => Key::DelayMemoryLimitRefused,
            Self::Disk => Key::DelayDiskLimitRefused,
        }
    }

    /// What `policy` keeps for it, as its field shows it.
    fn shown(self, policy: &DelayPolicyPreferences) -> String {
        match self {
            Self::Memory => policy.memory_mib.to_string(),
            Self::Disk => policy.disk_gib.unwrap_or(0).to_string(),
        }
    }

    /// `policy` with the limit typed as `typed`; `None` when it does not
    /// read as one.
    pub(super) fn typed(
        self,
        policy: DelayPolicyPreferences,
        typed: &str,
    ) -> Option<DelayPolicyPreferences> {
        let typed = typed.trim();
        if typed.is_empty() || !typed.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let value: u32 = typed.parse().ok()?;
        let next = match self {
            Self::Memory => DelayPolicyPreferences {
                memory_mib: value,
                ..policy
            },
            Self::Disk => DelayPolicyPreferences {
                disk_gib: (value > 0).then_some(value),
                ..policy
            },
        };
        next.is_valid().then_some(next)
    }
}

/// A limit's field and whether its text was refused.
#[derive(Debug)]
struct LimitField {
    input: Entity<TextInput>,
    refused: bool,
    _event: Subscription,
}

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct PolicyRow {
    /// The policy as last read or saved; `None` until the first answer.
    shown: Option<DelayPolicyPreferences>,
    /// A read or a save is in flight.
    busy: bool,
    /// Why the last read or save failed.
    problem: Option<String>,
    memory: Option<LimitField>,
    disk: Option<LimitField>,
    /// The language the fields are named in.
    language: Option<Language>,
}

impl PolicyRow {
    /// The page is left: the quick control may save how a delay goes down
    /// before it comes back, so the policy is read again then.
    pub(super) fn leave(&mut self) {
        self.shown = None;
        self.problem = None;
    }

    fn needs_read(&self) -> bool {
        self.shown.is_none() && !self.busy && self.problem.is_none()
    }

    /// The profile shown; the least work before it is read.
    pub(super) fn profile(&self) -> DelayProfile {
        self.shown
            .map_or(DelayProfile::Competitive, |policy| policy.profile)
    }

    /// Whether the profile shown keeps every source delayed.
    pub(super) fn keeps_all_delayed(&self) -> bool {
        !self.profile().allows_live_sources()
    }

    fn field(&self, limit: Limit) -> Option<&LimitField> {
        match limit {
            Limit::Memory => self.memory.as_ref(),
            Limit::Disk => self.disk.as_ref(),
        }
    }

    fn field_mut(&mut self, limit: Limit) -> Option<&mut LimitField> {
        match limit {
            Limit::Memory => self.memory.as_mut(),
            Limit::Disk => self.disk.as_mut(),
        }
    }

    #[cfg(test)]
    pub(super) fn shown(&self) -> Option<DelayPolicyPreferences> {
        self.shown
    }

    #[cfg(test)]
    pub(super) fn input(&self, limit: Limit) -> Option<(Entity<TextInput>, bool)> {
        self.field(limit)
            .map(|field| (field.input.clone(), field.refused))
    }
}

/// `bytes` in GB of 2^30 bytes, as Windows counts them, to one decimal
/// written as `language` writes it.
pub(in crate::views::settings) fn gigabytes(bytes: u64, language: Language) -> String {
    #[allow(clippy::cast_precision_loss)] // shown to one decimal
    let written = format!("{:.1}", bytes as f64 / f64::from(1_u32 << 30));
    match language {
        Language::English => written,
        Language::French | Language::Portuguese => written.replace('.', ","),
    }
}

/// `bytes` in whole MB of 2^20 bytes, rounded up.
fn megabytes(bytes: u64) -> String {
    bytes.div_ceil(1 << 20).to_string()
}

/// What holding `delay` would take, in words: the size, then what is
/// written, if anything.
pub(super) fn estimate_lines(
    estimate: &StorageEstimate,
    delay: StreamDelay,
    unit: DelayUnit,
    language: Language,
) -> Vec<String> {
    let delay = shown(delay, unit, language);
    let rate = (estimate.video_kbps.div_ceil(1000)).to_string();
    let memory = megabytes(estimate.memory_bytes);
    if estimate.disk_bytes == 0 {
        return vec![fill(
            Key::DelayEstimateMemory,
            language,
            &[("delay", &delay), ("rate", &rate), ("memory", &memory)],
        )];
    }
    vec![
        fill(
            Key::DelayEstimateDisk,
            language,
            &[
                ("delay", &delay),
                ("rate", &rate),
                ("disk", &gigabytes(estimate.disk_bytes, language)),
                ("memory", &memory),
            ],
        ),
        fill(
            Key::DelayEstimateWrites,
            language,
            &[
                ("second", &megabytes(estimate.bytes_per_second)),
                ("hour", &gigabytes(estimate.bytes_per_hour, language)),
            ],
        ),
    ]
}

/// The name of `mode`.
fn mode_key(mode: DelayStorageMode) -> Key {
    match mode {
        DelayStorageMode::Disk => Key::DelayStorageDisk,
        DelayStorageMode::Hybrid => Key::DelayStorageHybrid,
        DelayStorageMode::Memory => Key::DelayStorageMemory,
    }
}

fn preferences(cx: &App) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}

fn instant_delay(cx: &App) -> Option<Arc<dyn InstantDelayControl>> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.instant_delay.clone())
}

impl SettingsView {
    /// The profile, where the content waits, its limits and the estimate.
    pub(super) fn delay_storage_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        if self.delay.policy.needs_read() {
            self.read_delay_policy(cx);
        }
        let language = locale::language(cx);
        self.rename_limit_fields(language, cx);
        let panel = settings_panel(palette).child(section_title(
            text(Key::DelayStorageSection, language),
            None,
            palette,
        ));
        let problem = self
            .delay
            .policy
            .problem
            .clone()
            .map(|reason| error_note("delay-policy-problem", reason, palette));
        let Some(policy) = self.delay.policy.shown else {
            return panel
                .children(problem)
                .child(note(text(Key::DelayReading, language), palette));
        };
        let offered = OFFERED
            .iter()
            .position(|(known, _)| *known == policy.profile)
            .unwrap_or_default();
        let profile = self.delay_policy_choice(
            PROFILE,
            Key::DelayProfileTitle,
            &OFFERED.map(|(_, key)| key),
            offered,
            |policy, index| DelayPolicyPreferences {
                profile: OFFERED
                    .get(index)
                    .map_or(policy.profile, |(known, _)| *known),
                ..policy
            },
            palette,
            cx,
        );
        let about = match policy.profile {
            DelayProfile::Competitive => Key::DelayProfileCompetitiveHelp,
            DelayProfile::Balanced => Key::DelayProfileBalancedHelp,
            DelayProfile::Cinematic => Key::DelayProfileCinematicHelp,
        };
        let mut panel = panel
            .child(profile)
            .child(note(text(about, language), palette));
        let mode = policy.effective_storage();
        if policy.profile.allows_storage_choice() {
            let selected = DelayStorageMode::ALL
                .iter()
                .position(|known| *known == mode)
                .unwrap_or_default();
            panel = panel
                .child(self.delay_policy_choice(
                    STORAGE,
                    Key::DelayStorageTitle,
                    &DelayStorageMode::ALL.map(mode_key),
                    selected,
                    |policy, index| {
                        DelayPolicyPreferences {
                            storage: DelayStorageMode::ALL
                                .get(index)
                                .copied()
                                .unwrap_or(policy.storage),
                            ..policy
                        }
                    },
                    palette,
                    cx,
                ))
                .child(note(
                    text(
                        match mode {
                            DelayStorageMode::Disk => Key::DelayStorageDiskHelp,
                            DelayStorageMode::Hybrid => Key::DelayStorageHybridHelp,
                            DelayStorageMode::Memory => Key::DelayStorageMemoryHelp,
                        },
                        language,
                    ),
                    palette,
                ));
        }
        let mut limits = div().flex().flex_wrap().gap(px(spacing::L));
        if mode != DelayStorageMode::Disk {
            limits = limits.children(self.delay_limit_field(Limit::Memory, language, palette));
        }
        if mode != DelayStorageMode::Memory {
            limits = limits.children(self.delay_limit_field(Limit::Disk, language, palette));
        }
        if mode != DelayStorageMode::Memory {
            panel = panel
                .child(self.delay_performance_row(policy.performance, palette, cx))
                .child(note(text(Key::DelayPerformanceWhere, language), palette));
        }
        panel
            .child(limits)
            .children(self.delay_estimate(language, palette, cx))
            .children(problem)
    }

    /// Performance mode: how the delay's file goes to the disk (ADR-0414).
    fn delay_performance_row(
        &mut self,
        on: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let title = text(Key::DelayPerformance, language);
        let about = if on {
            Key::DelayPerformanceOnHelp
        } else {
            Key::DelayPerformanceOffHelp
        };
        let focus = self.focus.get(PERFORMANCE, 0, cx);
        let switch = self
            .focusable(
                toggle((PERFORMANCE, 0u64), on, palette)
                    .role(Role::Switch)
                    .aria_label(title)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.edit_delay_policy(
                    |policy| DelayPolicyPreferences {
                        performance: !policy.performance,
                        ..policy
                    },
                    cx,
                );
            }))
            .into_any_element();
        row(title, text(about, language), Some(switch), palette)
    }

    /// What a channel does when its delayed content cannot be used.
    pub(super) fn delay_failure_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let policy = self.delay.policy.shown?;
        let language = locale::language(cx);
        let choice = self.delay_policy_choice(
            FAILURE,
            Key::DelayFailureTitle,
            &[Key::DelayFailureFill, Key::DelayFailureStop],
            usize::from(policy.failure == DelayFailure::Stop),
            |policy, index| DelayPolicyPreferences {
                failure: if index == 1 {
                    DelayFailure::Stop
                } else {
                    DelayFailure::Fill
                },
                ..policy
            },
            palette,
            cx,
        );
        let about = match policy.failure {
            DelayFailure::Fill => Key::DelayFailureFillHelp,
            DelayFailure::Stop => Key::DelayFailureStopHelp,
        };
        Some(
            settings_panel(palette)
                .child(section_title(
                    text(Key::DelayFailureSection, language),
                    None,
                    palette,
                ))
                .child(choice)
                .child(note(text(about, language), palette)),
        )
    }

    /// How a lower delay is reached: little by little or at once, and
    /// whether what a skip jumps over is saved.
    pub(super) fn delay_lowering_rows(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        let Some(policy) = self.delay.policy.shown else {
            return Vec::new();
        };
        let language = locale::language(cx);
        let gradual = text(Key::DelayLowerGradual, language);
        let save = text(Key::DelayLowerSave, language);
        vec![
            self.delay_live_row(
                (LOWERING, 0),
                gradual,
                gradual.to_owned(),
                policy.gradual,
                palette,
                cx,
                |view, cx| {
                    view.edit_delay_policy(
                        |policy| DelayPolicyPreferences {
                            gradual: !policy.gradual,
                            ..policy
                        },
                        cx,
                    );
                },
            ),
            self.delay_live_row(
                (LOWERING, 1),
                save,
                save.to_owned(),
                policy.save_skipped,
                palette,
                cx,
                |view, cx| {
                    view.edit_delay_policy(
                        |policy| DelayPolicyPreferences {
                            save_skipped: !policy.save_skipped,
                            ..policy
                        },
                        cx,
                    );
                },
            ),
        ]
    }

    /// What the longest delay of the page would take, and a warning when
    /// the limits do not hold it.
    fn delay_estimate(
        &self,
        language: Language,
        palette: &Palette,
        cx: &Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        let unit = self
            .delay
            .saved
            .as_ref()
            .map_or(DelayUnit::Seconds, |saved| saved.unit);
        let delay = self.delay.plan.longest(self.delay.draft.value());
        let Some(estimate) = instant_delay(cx).and_then(|control| control.estimate(delay)) else {
            return Vec::new();
        };
        let mut lines: Vec<_> = estimate_lines(&estimate, delay, unit, language)
            .into_iter()
            .map(|line| note(line, palette).into_any_element())
            .collect();
        if !estimate.within_budget {
            let over = text(Key::DelayEstimateOver, language);
            lines.push(
                error_note("delay-over-budget", over, palette)
                    .aria_label(over)
                    .into_any_element(),
            );
        }
        lines
    }

    /// A choice of the policy titled `title`, saved as soon as it changes
    /// by `edit`.
    #[allow(clippy::too_many_arguments)] // one choice, each part named
    fn delay_policy_choice(
        &mut self,
        id: &'static str,
        title: Key,
        options: &[Key],
        selected: usize,
        edit: fn(DelayPolicyPreferences, usize) -> DelayPolicyPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let labels: Vec<SharedString> = options
            .iter()
            .map(|key| text(*key, language).into())
            .collect();
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = std::rc::Rc::new(move |index, _, cx| {
            let _ = this.update(cx, |view, cx| {
                if index != selected {
                    view.edit_delay_policy(move |policy| edit(policy, index), cx);
                }
            });
        });
        let focus = self.focus.get(id, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(title, language);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(spacing::M))
            .child(
                div()
                    .max_w_full()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title),
            )
            .child(
                choice(id, &labels, selected, &focus, ringed, palette, &on_select)
                    .aria_label(title),
            )
    }

    /// The field of `limit`, with its help or why its text is refused.
    fn delay_limit_field(
        &self,
        limit: Limit,
        language: Language,
        palette: &Palette,
    ) -> Option<Div> {
        let held = self.delay.policy.field(limit)?;
        let bounds = [
            ("least", MIN_DELAY_MEMORY_MIB.to_string()),
            ("most", MAX_DELAY_MEMORY_MIB.to_string()),
            ("disk", MAX_DELAY_DISK_GIB.to_string()),
        ];
        let bounds: Vec<(&str, &str)> = bounds
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let message = if held.refused {
            FieldMessage::Error(fill(limit.refusal(), language, &bounds).into())
        } else {
            FieldMessage::Help(fill(limit.help(), language, &bounds).into())
        };
        Some(div().w(px(260.0)).child(field(
            text(limit.label(), language),
            held.input.clone(),
            message,
            palette,
        )))
    }

    /// Read the policy on the background executor.
    fn read_delay_policy(&mut self, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        self.delay.policy.busy = true;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { preferences.delay_policy() })
                .await;
            this.update(cx, |view, cx| {
                view.delay.policy.busy = false;
                match read {
                    Ok(policy) => {
                        view.delay.policy.shown = Some(policy.unwrap_or_default());
                        view.make_limit_fields(cx);
                    }
                    Err(error) => {
                        view.delay.policy.problem = Some(fill(
                            Key::DelayPolicyNotRead,
                            locale::language(cx),
                            &[("reason", error.to_string().as_str())],
                        ));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// New fields holding the limits.
    fn make_limit_fields(&mut self, cx: &mut Context<'_, Self>) {
        let Some(policy) = self.delay.policy.shown else {
            return;
        };
        let language = locale::language(cx);
        let make = |limit: Limit, cx: &mut Context<'_, Self>| {
            let input = cx.new(|cx| {
                TextInput::plain("", text(limit.label(), language), FIELD_BYTES, cx)
                    .with_text(&limit.shown(&policy))
            });
            let event = cx.subscribe(
                &input,
                move |view, _, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Changed => view.delay_limit_typed(limit, cx),
                    TextInputEvent::Submitted => view.save_delay_limit(limit, cx),
                    TextInputEvent::Cancelled => {}
                },
            );
            Some(LimitField {
                input,
                refused: false,
                _event: event,
            })
        };
        self.delay.policy.memory = make(Limit::Memory, cx);
        self.delay.policy.disk = make(Limit::Disk, cx);
        self.delay.policy.language = Some(language);
    }

    /// The language changed since the fields were made: rename them.
    fn rename_limit_fields(&mut self, language: Language, cx: &mut Context<'_, Self>) {
        let row = &mut self.delay.policy;
        if row.language.is_none_or(|named| named == language) {
            return;
        }
        row.language = Some(language);
        for limit in [Limit::Memory, Limit::Disk] {
            if let Some(input) = self
                .delay
                .policy
                .field(limit)
                .map(|field| field.input.clone())
            {
                input.update(cx, |input, cx| {
                    input.set_labels("", text(limit.label(), language), cx);
                });
            }
        }
    }

    /// The text of `limit` changed: say at once whether it reads.
    fn delay_limit_typed(&mut self, limit: Limit, cx: &mut Context<'_, Self>) {
        self.read_limit(limit, cx);
        cx.notify();
    }

    /// The policy with the text of `limit`, marking its field when it does
    /// not read.
    fn read_limit(
        &mut self,
        limit: Limit,
        cx: &mut Context<'_, Self>,
    ) -> Option<DelayPolicyPreferences> {
        let policy = self.delay.policy.shown?;
        let field = self.delay.policy.field_mut(limit)?;
        let next = limit.typed(policy, field.input.read(cx).text());
        field.refused = next.is_none();
        let state = if field.refused {
            FieldState::Invalid
        } else {
            FieldState::Normal
        };
        field
            .input
            .update(cx, |input, cx| input.set_state(state, cx));
        next
    }

    /// Enter in the field of `limit`: save it when it reads as one.
    pub(super) fn save_delay_limit(&mut self, limit: Limit, cx: &mut Context<'_, Self>) {
        let Some(next) = self.read_limit(limit, cx) else {
            cx.notify();
            return;
        };
        if Some(next) != self.delay.policy.shown {
            self.edit_delay_policy(
                move |saved| match limit {
                    Limit::Memory => DelayPolicyPreferences {
                        memory_mib: next.memory_mib,
                        ..saved
                    },
                    Limit::Disk => DelayPolicyPreferences {
                        disk_gib: next.disk_gib,
                        ..saved
                    },
                },
                cx,
            );
        }
    }

    /// Save the policy saved now changed by `edit`, on the background
    /// executor; one save at a time.
    fn edit_delay_policy(
        &mut self,
        edit: impl FnOnce(DelayPolicyPreferences) -> DelayPolicyPreferences + Send + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(preferences), Some(held)) = (preferences(cx), self.delay.policy.shown) else {
            return;
        };
        if self.delay.policy.busy {
            return;
        }
        self.delay.policy.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    // Settings that cannot be read are saved over with the
                    // ones shown.
                    let saved = preferences
                        .delay_policy()
                        .map_or(held, Option::unwrap_or_default);
                    let next = edit(saved);
                    preferences.save_delay_policy(next).map(|()| next)
                })
                .await;
            this.update(cx, |view, cx| {
                view.delay.policy.busy = false;
                match result {
                    Ok(next) => {
                        view.delay.policy.problem = None;
                        view.delay.policy.shown = Some(next);
                        // The quick control shows how a delay goes down.
                        note_saved(cx);
                    }
                    Err(error) => {
                        view.delay.policy.problem = Some(fill(
                            Key::DelayPolicyNotSaved,
                            locale::language(cx),
                            &[("reason", error.to_string().as_str())],
                        ));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
