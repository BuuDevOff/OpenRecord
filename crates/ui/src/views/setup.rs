//! The installer's window (ADR-0371): a small window of the app's glass
//! that says what will be installed, installs it and says how it went,
//! beside the studio in small, whose parts light up meanwhile.
//! The uninstaller is the same window with another question, and an update
//! shows only its progress and closes by itself.
//!
//! The work goes on in the background executor. The window cannot be
//! closed during it: Windows is changing files under a permission already
//! given, and what comes after them would be lost.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, img, linear_color_stop, linear_gradient, point, prelude::*, relative, size, Animation,
    AnimationExt, App, Bounds, Context, Div, FocusHandle, FontWeight, Image, ImageFormat,
    KeyDownEvent, Render, Role, ScrollHandle, SharedString, Stateful, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
};
use gpui_platform::application;
use openrecord_application::ports::program_setup::{
    Found, ProgramSetup, SetupChoices, SetupDone, SetupProblem,
};
use openrecord_application::ports::system_contrast::SystemContrast;
use openrecord_application::ports::system_languages::SystemLanguages;
use openrecord_application::ports::system_motion::SystemMotion;
use openrecord_application::ports::telemetry_consent::TelemetryRule;
use openrecord_application::ports::window_backdrop::{WindowBackdrop, CORNER_RADIUS};

use super::settings::statistics_choices::FIELDS_PAGE;
use super::shell::{light, LOGO_PNG};
use super::title_bar::setup_bar;
use crate::app::await_window;
use crate::assets::Assets;
use crate::backdrop;
use crate::components::{
    button, glass_panel, icon, mini_studio, motion, steps, tab_stop, toggle, ButtonKind, IconName,
    StudioPart, SWITCH_RADIUS,
};
use crate::locale::{self, fill, text, Key, Locale};
use crate::native::opened_size;
use crate::theme::{Contrast, Palette, ThemeSettings, Transparency};
use crate::tokens::{font_size, icon_size, line_height, px, radius, spacing};

/// The size of the installer's window, in logical pixels.
const INSTALL_WIDTH: f32 = 860.0;
const HEIGHT: f32 = 580.0;
/// Width of the half with the studio in small, and of that drawing.
const HERO: f32 = 396.0;
const STUDIO: f32 = 340.0;
/// Size of the logo there.
const LOGO: f32 = 56.0;
/// Width of the window when it uninstalls or updates.
const WIDTH: f32 = 500.0;
/// Its height when it uninstalls: a sentence and two buttons.
const UNINSTALL_HEIGHT: f32 = 270.0;
/// Its height when it only shows the progress of an update.
const UPDATE_HEIGHT: f32 = 170.0;

/// How far an arrow and a page key move the terms.
const LINE: f32 = 40.0;
const PAGE: f32 = 200.0;
/// Width of the titles of the terms.
const TERM: f32 = 190.0;

/// Height of the progress bar.
const BAR: f32 = 6.0;
/// The share of the bar that is lit.
const LIT: f32 = 0.3;
/// How long the light takes to go through the parts of the studio.
const TOUR: Duration = Duration::from_secs(5);
/// How long the light takes to go across the bar and back.
const SWEEP: Duration = Duration::from_millis(2_400);

/// What the window is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupTask {
    /// Ask, then install.
    Install,
    /// Install at once, changing no choice, and close.
    Update,
    /// Ask, then uninstall.
    Uninstall,
}

/// What the window reads of the system.
#[allow(missing_debug_implementations)]
pub struct SetupSystem {
    /// The languages the person prefers.
    pub languages: Arc<dyn SystemLanguages>,
    /// The contrast and the transparency they asked for.
    pub contrast: Arc<dyn SystemContrast>,
    /// Whether they want less motion.
    pub motion: Arc<dyn SystemMotion>,
    /// The compositor, which rounds the window.
    pub backdrop: Arc<dyn WindowBackdrop>,
}

/// How the installer ended.
pub type SetupResult = Result<SetupDone, SetupProblem>;

/// Show the window until it closes. `None` when it could not open: nothing
/// was done. A person who closes it without a choice declined.
#[must_use]
pub fn run_setup(
    setup: Arc<dyn ProgramSetup>,
    task: SetupTask,
    system: &SetupSystem,
) -> Option<SetupResult> {
    let opened = Rc::new(Cell::new(false));
    let ended = Rc::new(Cell::new(None));
    let (window_opened, result) = (Rc::clone(&opened), Rc::clone(&ended));
    let locale = Locale::from_system(&*system.languages);
    let compositor = Arc::clone(&system.backdrop);
    let reduced = system.motion.reduces_motion() == Some(true);
    let settings = ThemeSettings {
        contrast: if system.contrast.high_contrast() {
            Contrast::High
        } else {
            Contrast::Standard
        },
        transparency: if system.contrast.reduces_transparency() {
            Transparency::Reduced
        } else {
            Transparency::Standard
        },
        ..ThemeSettings::default()
    };
    application().with_assets(Assets).run(move |cx: &mut App| {
        cx.set_global(locale);
        cx.set_reduce_motion(reduced);
        let found = setup.find();
        let title = text(title(task, &found), locale.language());
        let (width, height) = match task {
            SetupTask::Install => (INSTALL_WIDTH, HEIGHT),
            SetupTask::Uninstall => (WIDTH, UNINSTALL_HEIGHT),
            SetupTask::Update => (WIDTH, UPDATE_HEIGHT),
        };
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.0), px(15.0))),
            }),
            is_resizable: false,
            window_background: settings.background_appearance(),
            ..Default::default()
        };
        let opening = cx.open_window(options, move |window, cx| {
            opened_size::keep(WindowBounds::Windowed(bounds), window);
            let rounded = backdrop::native_window(window)
                .is_some_and(|window| compositor.round_corners(window));
            cx.new(|cx| {
                let mut view = SetupView::new(setup, task, found, settings, result, window, cx);
                view.rounded = rounded;
                view
            })
        });
        await_window(opening, window_opened, App::quit, cx);
        cx.activate(true);
    });
    opened
        .get()
        .then(|| ended.get().unwrap_or(Err(SetupProblem::Declined)))
}

/// The heading before anything is done.
fn title(task: SetupTask, found: &Found) -> Key {
    match (task, &found.installed) {
        (SetupTask::Uninstall, _) => Key::SetupUninstall,
        (SetupTask::Install, None) => Key::SetupInstall,
        (SetupTask::Install, Some(version)) if *version == found.version => Key::SetupReinstall,
        (SetupTask::Install | SetupTask::Update, _) => Key::SetupUpdate,
    }
}

/// The titles and paragraphs of the terms of `version`.
fn terms_of(version: &str) -> Vec<(Key, Key)> {
    let as_is = (Key::SetupTermsAsIsTitle, Key::SetupTermsAsIs);
    let own = (Key::SetupTermsUseTitle, Key::SetupTermsUse);
    let data = (Key::SetupTermsDataTitle, Key::SetupTermsData);
    match TelemetryRule::of(version) {
        TelemetryRule::Required => {
            let stage = if version.contains("-beta") {
                Key::SetupTermsBeta
            } else {
                Key::SetupTermsAlpha
            };
            let join = (Key::SetupTermsJoinTitle, Key::SetupTermsJoin);
            vec![(Key::SetupTermsTestTitle, stage), as_is, own, join, data]
        }
        TelemetryRule::UnlessRefused => {
            let sends = (Key::SetupTermsStableTitle, Key::SetupTermsStable);
            vec![as_is, own, sends, data]
        }
    }
}

/// Why it did not work, and what to do.
fn reason(problem: SetupProblem) -> Key {
    match problem {
        SetupProblem::Running => Key::SetupRunning,
        SetupProblem::CameraInUse => Key::SetupCameraInUse,
        SetupProblem::NoSpace => Key::SetupNoSpace,
        SetupProblem::Declined => Key::SetupDeclined,
        SetupProblem::Failed => Key::SetupFailed,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The terms, before an installation is chosen (ADR-0375).
    Terms,
    /// The person has not started it.
    Asking,
    Working,
    Ended(SetupResult),
}

/// The window's content.
struct SetupView {
    setup: Arc<dyn ProgramSetup>,
    task: SetupTask,
    found: Found,
    choices: SetupChoices,
    stage: Stage,
    /// The last result, for who opened the window.
    ended: Rc<Cell<Option<SetupResult>>>,
    settings: ThemeSettings,
    /// Whether the compositor rounds the window.
    rounded: bool,
    logo: Arc<Image>,
    /// Where the terms are read.
    scroll: ScrollHandle,
    focus: FocusHandle,
}

impl SetupView {
    fn new(
        setup: Arc<dyn ProgramSetup>,
        task: SetupTask,
        found: Found,
        settings: ThemeSettings,
        ended: Rc<Cell<Option<SetupResult>>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let view = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            view.read_with(cx, |view, _| view.stage != Stage::Working)
                .unwrap_or(true)
        });
        let choices = SetupChoices {
            camera: found.camera.is_some(),
            // Who removed the shortcut does not get it back.
            desktop: found.installed.is_none() || found.desktop,
        };
        let mut view = Self {
            setup,
            task,
            found,
            choices,
            stage: if task == SetupTask::Install {
                Stage::Terms
            } else {
                Stage::Asking
            },
            scroll: ScrollHandle::new(),
            ended,
            settings,
            rounded: false,
            logo: Arc::new(Image::from_bytes(ImageFormat::Png, LOGO_PNG.to_vec())),
            focus,
        };
        if task == SetupTask::Update {
            view.start(window, cx);
        }
        view
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.stage == Stage::Working {
            return;
        }
        self.stage = Stage::Working;
        // The button that had it is gone.
        window.focus(&self.focus, cx);
        cx.notify();
        let (setup, task, choices) = (Arc::clone(&self.setup), self.task, self.choices);
        let work = cx.background_executor().spawn(async move {
            match task {
                SetupTask::Install => setup.install(choices),
                SetupTask::Update => setup.update(),
                SetupTask::Uninstall => setup.uninstall(),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.stage = Stage::Ended(result);
                view.ended.set(Some(result));
                if view.task == SetupTask::Update {
                    window.remove_window();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What the main button does.
    fn act(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match (self.stage, self.task) {
            (Stage::Working, _) => {}
            (Stage::Terms, _) => {
                self.stage = Stage::Asking;
                window.focus(&self.focus, cx);
                cx.notify();
            }
            (Stage::Asking | Stage::Ended(Err(_)), _) => self.start(window, cx),
            (Stage::Ended(Ok(_)), SetupTask::Uninstall) => window.remove_window(),
            (Stage::Ended(Ok(_)), _) => {
                self.setup.open();
                window.remove_window();
            }
        }
    }

    /// Tab goes round the controls, Enter is the main button and Escape
    /// closes.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "tab" if modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "down" if self.stage == Stage::Terms => self.read_on(LINE, cx),
            "up" if self.stage == Stage::Terms => self.read_on(-LINE, cx),
            "pagedown" if self.stage == Stage::Terms => self.read_on(PAGE, cx),
            "pageup" if self.stage == Stage::Terms => self.read_on(-PAGE, cx),
            "escape" if self.stage != Stage::Working => window.remove_window(),
            // On a control, Enter is that control's.
            "enter" if self.focus.is_focused(window) && !event.is_held => self.act(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Move the terms by `by`, no further than their ends.
    fn read_on(&self, by: f32, cx: &mut Context<'_, Self>) {
        let at = self.scroll.offset();
        let end = self.scroll.max_offset().y;
        self.scroll
            .set_offset(point(at.x, (at.y - px(by)).clamp(-end, px(0.0))));
        cx.notify();
    }

    /// The terms of this version: a test version says what taking part
    /// means, a stable one where to turn the telemetry off.
    fn terms(&self, palette: &Palette, cx: &App) -> impl IntoElement {
        let language = locale::language(cx);
        let said = terms_of(&self.found.version)
            .into_iter()
            .map(|(title, body)| {
                let (title, body) = (text(title, language), text(body, language));
                div()
                    .id(title)
                    .role(Role::Label)
                    .aria_label(format!("{title}. {body}"))
                    .flex()
                    .gap(px(spacing::L))
                    .line_height(px(line_height::BODY))
                    .child(
                        div()
                            .flex_none()
                            .w(px(TERM))
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(palette.text_muted)
                            .child(body),
                    )
            });
        glass_panel(palette).flex_1().min_h_0().child(
            div()
                .id("setup-terms")
                .debug_selector(|| "setup-terms".to_owned())
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .flex()
                .flex_col()
                .gap(px(spacing::M))
                .p(px(spacing::L))
                .children(said),
        )
    }

    /// The heading, and the sentence under it.
    fn said(&self, language: locale::Language) -> (Key, SharedString) {
        let say = |key: Key| SharedString::from(text(key, language));
        match self.stage {
            Stage::Asking if self.task == SetupTask::Uninstall => {
                (Key::SetupUninstall, say(Key::SetupUninstallHelp))
            }
            Stage::Terms | Stage::Asking | Stage::Working => {
                let version = self.found.version.as_str();
                let line = match self.found.installed.as_deref() {
                    _ if self.task == SetupTask::Uninstall => String::new(),
                    Some(installed) if installed != version => fill(
                        Key::SetupVersionReplaces,
                        language,
                        &[("version", version), ("installed", installed)],
                    ),
                    _ => fill(Key::SetupVersion, language, &[("version", version)]),
                };
                let heading = match (self.stage, self.task) {
                    (Stage::Working, SetupTask::Uninstall) => Key::SetupUninstalling,
                    (Stage::Working, _) => Key::SetupInstalling,
                    (Stage::Terms, _) => Key::SetupTerms,
                    _ => title(self.task, &self.found),
                };
                (heading, line.into())
            }
            Stage::Ended(Ok(done)) => match (self.task, done.camera) {
                (SetupTask::Uninstall, true) => {
                    (Key::SetupUninstalled, say(Key::SetupUninstalledHelp))
                }
                (SetupTask::Uninstall, false) => {
                    (Key::SetupUninstalled, say(Key::SetupUninstalledCamera))
                }
                (_, true) => (Key::SetupInstalled, say(Key::SetupInstalledHelp)),
                (_, false) => (Key::SetupInstalled, say(Key::SetupInstalledNoCamera)),
            },
            Stage::Ended(Err(problem)) => {
                let heading = if self.task == SetupTask::Uninstall {
                    Key::SetupNotUninstalled
                } else {
                    Key::SetupNotInstalled
                };
                (heading, say(reason(problem)))
            }
        }
    }

    /// The half with the app: its name, what it does, and the studio in
    /// small, a part of which is lit after another while it installs.
    fn hero(&self, palette: &Palette, cx: &App) -> impl IntoElement {
        let language = locale::language(cx);
        let look = *palette;
        let studio = if self.stage == Stage::Working {
            div()
                .with_animation("studio", Animation::new(TOUR).repeat(), move |frame, at| {
                    frame.child(mini_studio("setup-studio", &look, STUDIO, part_at(at)))
                })
                .into_any_element()
        } else {
            mini_studio("setup-studio", palette, STUDIO, None).into_any_element()
        };
        div()
            .flex_none()
            .w(px(HERO))
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .pl(px(28.0))
            .pt(px(spacing::L))
            .pb(px(32.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::M))
                    .child(img(Arc::clone(&self.logo)).flex_none().size(px(LOGO)))
                    .child(
                        div()
                            .w(px(STUDIO))
                            .text_size(px(font_size::DISPLAY))
                            .line_height(px(line_height::DISPLAY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text(Key::SetupTagline, language)),
                    ),
            )
            .child(studio)
    }

    /// Where the installation is: choose, install, ready.
    fn steps(&self, palette: &Palette, cx: &App) -> impl IntoElement {
        let language = locale::language(cx);
        let names = [
            Key::SetupStepTerms,
            Key::SetupStepChoose,
            Key::SetupStepInstall,
            Key::SetupStepReady,
        ]
        .map(|key| text(key, language));
        let at = match self.stage {
            Stage::Terms => 0,
            Stage::Asking => 1,
            Stage::Working | Stage::Ended(Err(_)) => 2,
            Stage::Ended(Ok(_)) => 3,
        };
        steps(&names, at, names[at].to_owned(), palette)
    }

    /// What Open Record offers when it first opens.
    fn next(palette: &Palette, cx: &App) -> impl IntoElement {
        let language = locale::language(cx);
        glass_panel(palette)
            .gap(px(spacing::M))
            .p(px(spacing::L))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text(Key::SetupNext, language)),
            )
            .children(
                [
                    (IconName::Layout, Key::SetupNextTheme),
                    (IconName::Play, Key::SetupNextTour),
                    (IconName::Live, Key::SetupNextChannels),
                ]
                .map(|(glyph, said)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing::M))
                        .child(icon(glyph, icon_size::MD, palette.accent_text))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_height(px(line_height::BODY))
                                .text_color(palette.text_muted)
                                .child(text(said, language)),
                        )
                }),
            )
    }

    /// The heading with its sentence, and a mark once it ended.
    fn heading(&self, palette: &Palette, cx: &App) -> impl IntoElement {
        let (heading, line) = self.said(locale::language(cx));
        let heading = text(heading, locale::language(cx));
        let mark = match self.stage {
            Stage::Ended(Ok(_)) => Some((IconName::Check, palette.accent_text)),
            Stage::Ended(Err(_)) => Some((IconName::Warning, palette.error_text)),
            Stage::Terms | Stage::Asking | Stage::Working => None,
        };
        div()
            .id("setup-heading")
            .role(Role::Status)
            .aria_label(format!("{heading}. {line}"))
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::S))
                    .children(mark.map(|(glyph, color)| icon(glyph, icon_size::LG, color)))
                    .child(
                        div()
                            .text_size(px(font_size::HEADING))
                            .line_height(px(line_height::HEADING))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading),
                    ),
            )
            .when(!line.is_empty(), |heading| {
                heading.child(
                    div()
                        .line_height(px(line_height::BODY))
                        .text_color(palette.text_muted)
                        .child(line),
                )
            })
    }

    /// The camera and the desktop shortcut.
    fn options(
        &self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let say = |key: Key| text(key, language);
        let supported = self.found.camera.is_some();
        let camera_help = if supported {
            Key::SetupCameraHelp
        } else {
            Key::SetupCameraNeeds
        };
        let camera = toggle("setup-camera", self.choices.camera, palette)
            .debug_selector(|| "setup-camera".to_owned())
            .aria_label(format!("{}. {}", say(Key::SetupCamera), say(camera_help)));
        let camera = if supported {
            let camera = camera.on_click(cx.listener(|view, _, _, cx| {
                view.choices.camera = !view.choices.camera;
                cx.notify();
            }));
            tab_stop(camera, "setup-camera", SWITCH_RADIUS, palette, window, cx)
        } else {
            camera.opacity(0.45).cursor_default()
        };
        let desktop = toggle("setup-desktop", self.choices.desktop, palette)
            .debug_selector(|| "setup-desktop".to_owned())
            .aria_label(say(Key::SetupDesktop))
            .on_click(cx.listener(|view, _, _, cx| {
                view.choices.desktop = !view.choices.desktop;
                cx.notify();
            }));
        let desktop = tab_stop(desktop, "setup-desktop", SWITCH_RADIUS, palette, window, cx);
        glass_panel(palette)
            .gap(px(spacing::L))
            .p(px(spacing::L))
            .child(option(
                say(Key::SetupCamera),
                Some(say(camera_help)),
                camera,
                palette,
            ))
            .child(option(say(Key::SetupDesktop), None, desktop, palette))
    }

    /// The button that leaves, and the one that goes on.
    fn buttons(
        &self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let uninstalls = self.task == SetupTask::Uninstall;
        let (leave, act) = match self.stage {
            Stage::Terms => (
                Some(Key::SetupActionCancel),
                (Key::SetupTermsAccept, ButtonKind::Primary),
            ),
            Stage::Asking if uninstalls => (
                Some(Key::SetupActionCancel),
                (Key::SetupActionUninstall, ButtonKind::Danger),
            ),
            Stage::Asking => (
                Some(Key::SetupActionCancel),
                (Key::SetupActionInstall, ButtonKind::Primary),
            ),
            Stage::Ended(Err(_)) => (
                Some(Key::SetupActionClose),
                (Key::SetupActionRetry, ButtonKind::Primary),
            ),
            Stage::Ended(Ok(_)) if uninstalls => {
                (None, (Key::SetupActionClose, ButtonKind::Primary))
            }
            Stage::Ended(Ok(_)) => (
                Some(Key::SetupActionClose),
                (Key::SetupActionOpen, ButtonKind::Primary),
            ),
            Stage::Working => return div(),
        };
        let language = locale::language(cx);
        let leave = leave.map(|label| {
            let leave = button(
                "setup-leave",
                text(label, language),
                ButtonKind::Quiet,
                false,
                palette,
            )
            .debug_selector(|| "setup-leave".to_owned())
            .on_click(|_, window, _| window.remove_window());
            tab_stop(leave, "setup-leave", radius::MD, palette, window, cx)
        });
        let act = button("setup-act", text(act.0, language), act.1, false, palette)
            .debug_selector(|| "setup-act".to_owned())
            .on_click(cx.listener(|view, _, window, cx| view.act(window, cx)));
        let more = (self.stage == Stage::Terms).then(|| {
            let more = button(
                "setup-terms-more",
                text(Key::SetupTermsMore, language),
                ButtonKind::Quiet,
                false,
                palette,
            )
            .on_click(|_, _, cx| cx.open_url(FIELDS_PAGE));
            tab_stop(more, "setup-terms-more", radius::MD, palette, window, cx)
        });
        div()
            .flex()
            .justify_end()
            .gap(px(spacing::S))
            .children(more)
            .child(div().flex_1())
            .children(leave)
            .child(tab_stop(act, "setup-act", radius::MD, palette, window, cx))
    }
}

/// A choice: its name and help on the left, its switch on the right.
fn option(
    name: &'static str,
    help: Option<&'static str>,
    switch: Stateful<Div>,
    palette: &Palette,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(spacing::L))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .line_height(px(line_height::BODY))
                .child(div().font_weight(FontWeight::MEDIUM).child(name))
                .children(help.map(|help| {
                    div()
                        .text_size(px(font_size::LABEL))
                        .line_height(px(line_height::LABEL))
                        .text_color(palette.text_muted)
                        .child(help)
                })),
        )
        .child(switch)
}

/// The part of the studio in the light, `at` of the way through its tour;
/// none at the end, where reduced motion leaves it.
fn part_at(at: f32) -> Option<StudioPart> {
    let mut end = 0.0;
    StudioPart::ALL.into_iter().find(|_| {
        end += 0.2;
        at < end
    })
}

/// Where the light of the bar starts, `at` of the way through its sweep.
/// It is back at the left at the end, where reduced motion leaves it.
fn sweep(at: f32) -> f32 {
    (1.0 - LIT) * (1.0 - (at * std::f32::consts::TAU).cos()) / 2.0
}

/// A light that goes back and forth: how much is left is not known.
fn progress(palette: &Palette) -> impl IntoElement {
    let shared = palette.shared;
    div()
        .id("setup-progress")
        .debug_selector(|| "setup-progress".to_owned())
        .role(Role::ProgressIndicator)
        .relative()
        .w_full()
        .h(px(BAR))
        .rounded_full()
        .overflow_hidden()
        .bg(palette.well)
        .child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(LIT))
                .rounded_full()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(shared.accent_bottom, 0.0),
                    linear_color_stop(shared.accent_top, 1.0),
                ))
                .with_animation("sweep", Animation::new(SWEEP).repeat(), |lit, at| {
                    lit.left(relative(sweep(at)))
                }),
        )
}

impl Render for SetupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = self.settings.palette();
        let [violet, indigo] = palette.lights;
        let installs = self.task == SetupTask::Install;
        let asks_to_install = self.stage == Stage::Asking && installs;
        let mut content = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(spacing::L))
            .when(installs, |content| content.child(self.steps(&palette, cx)))
            .child(self.heading(&palette, cx));
        if self.stage == Stage::Working {
            content = content.child(progress(&palette));
            if installs {
                content = content.child(
                    div()
                        .line_height(px(line_height::BODY))
                        .text_color(palette.text_muted)
                        .child(text(Key::SetupWorkingHelp, locale::language(cx))),
                );
            }
        }
        // Sure to come only where Open Record never was.
        if installs && matches!(self.stage, Stage::Ended(Ok(_))) && self.found.installed.is_none() {
            content = content.child(Self::next(&palette, cx));
        }
        if self.stage == Stage::Terms {
            content = content.child(self.terms(&palette, cx));
        }
        if asks_to_install {
            content = content.child(self.options(&palette, window, cx)).child(
                div()
                    .text_size(px(font_size::LABEL))
                    .line_height(px(line_height::LABEL))
                    .text_color(palette.text_muted)
                    .child(text(Key::SetupPermission, locale::language(cx))),
            );
        }
        let content = content
            // The terms take what is left.
            .when(self.stage != Stage::Terms, |content| {
                content.child(div().flex_1())
            })
            .child(self.buttons(&palette, window, cx));
        let step = match self.stage {
            Stage::Terms => 0_usize,
            Stage::Asking => 1,
            Stage::Working => 2,
            Stage::Ended(_) => 3,
        };
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .bg(palette.window)
            .when(self.rounded, |window| window.rounded(px(CORNER_RADIUS)))
            .border_1()
            .border_color(palette.edge)
            .text_color(palette.text)
            .text_size(px(font_size::BODY))
            .child(
                light(violet, 320.0, 220.0, 140.0)
                    .top(px(-120.0))
                    .left(px(-100.0)),
            )
            .child(
                light(indigo, 360.0, 220.0, 150.0)
                    .bottom(px(-140.0))
                    .right(px(-120.0)),
            )
            .child(setup_bar(&self.logo, &palette, window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .bg(palette.window_plate)
                    // The terms are read over the whole width.
                    .children(
                        (installs && self.stage != Stage::Terms).then(|| self.hero(&palette, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .p(px(spacing::XL))
                            .child(motion::enter(content, ("setup-stage", step))),
                    ),
            )
    }
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
