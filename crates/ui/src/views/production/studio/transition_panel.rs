//! The transition settings of studio mode (TASK.md 5.7b, ADR-0291): a
//! button (`controls.rs`) says which transition the next Program change
//! uses and opens a panel over the canvases, where each canvas's kind (cut,
//! fade, wipe or stinger), duration, wipe direction and stinger are
//! chosen, for both canvases at once by default.
//!
//! Every choice goes to the one [`StudioService`] of the run, whose
//! transition the Program views, Record, Go Live and the virtual camera
//! draw, and which is kept between runs; the stingers go through
//! [`StudioStingers`], whose reads block on the disk and run on the
//! background executor while the panel says so. A folder that cannot be
//! played leaves the transition as it was. Choosing Stinger before any
//! folder changes nothing yet: the panel asks for the folder; when the
//! folder of the last run is not read, it reads it again. While the panel
//! is closed, a line says that a stinger is drawn as a cut, and why.
//! A press outside the panel closes it.
//!
//! With two scenes chosen, the settings are those of the change from one to
//! the other (ADR-0463, [`motion`]).
//!
//! The controls are Tab stops: the arrow keys move in a choice and step a
//! number, Enter takes a typed number and so does leaving its field,
//! Escape puts the number back or closes the panel.

mod draw;
mod motion;
mod motion_draw;

use std::sync::Arc;

use gpui::{
    actions, prelude::*, ClickEvent, Context, Entity, FocusHandle, Focusable, KeyBinding, Pixels,
    Point, SharedString, Subscription, Window,
};
use openrecord_application::services::studio::stingers::{StingerError, StudioStingers};
use openrecord_application::services::studio::StudioService;
use openrecord_domain::studio::{
    Bezier, CanvasTarget, Easing, Motion, StingerSettings, StudioCanvas, StudioError, Transition,
    TransitionKind, WipeDirection,
};

use self::motion::{MotionPart, CURVE_BYTES};

use super::canvas_index;
use super::transition_model::{
    because, first_of, parse_ms, rate, refusal, step, stinger_refusal, FIRST_RATE, KINDS, RATES,
};
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::locale::{self, text, Key, Language, Locale};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};

actions!(
    studio_transition,
    [
        /// Close the transition settings, or put back the number typed.
        CloseTransitionSettings,
    ]
);

/// Key context of the panel; deeper than Production's, so Escape closes
/// the panel first.
const KEY_CONTEXT: &str = "StudioTransitionSettings";
/// Most bytes a number field takes.
const NUMBER_BYTES: usize = 12;

/// A number of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Number {
    /// How long a fade, a wipe or a motion lasts.
    Duration,
    /// When a stinger cuts to the new scene.
    CutPoint,
    /// How long a motion waits before it moves.
    Delay,
}

impl Number {
    const ALL: [Self; 3] = [Self::Duration, Self::CutPoint, Self::Delay];

    const fn index(self) -> usize {
        match self {
            Self::Duration => 0,
            Self::CutPoint => 1,
            Self::Delay => 2,
        }
    }

    const fn label(self) -> Key {
        match self {
            Self::Duration => Key::StudioDuration,
            Self::CutPoint => Key::StudioStingerCut,
            Self::Delay => Key::MotionDelay,
        }
    }
}

/// A number's field.
struct NumberField {
    input: Entity<TextInput>,
    /// What it was last filled with, to tell typing apart; `None` to fill
    /// it whatever it holds.
    written: Option<String>,
}

/// What a canvas last used, for the kinds its transition does not carry
/// now: a cut has no duration.
#[derive(Debug, Clone, Copy)]
struct Remembered {
    ms: u32,
    direction: WipeDirection,
    motion: Motion,
    /// The last curve, which another speed forgets.
    curve: Bezier,
}

/// The panel's Tab stops beside its fields.
pub(super) struct PanelFocus {
    /// The button that opens the panel.
    pub(super) opener: FocusHandle,
    pub(super) target: FocusHandle,
    pub(super) kind: FocusHandle,
    pub(super) direction: FocusHandle,
    pub(super) folder: FocusHandle,
    pub(super) rate: FocusHandle,
}

/// Whether the panel is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    Closed,
    /// Just opened: the kinds take the focus once drawn, so that Escape
    /// closes the panel however it was opened.
    Opening,
    Open,
}

/// The transition settings. See the module documentation.
pub(super) struct TransitionPanel {
    service: Arc<StudioService>,
    stingers: Option<Arc<StudioStingers>>,
    shown: Shown,
    /// The press that closed the panel, so that the button it was on does
    /// not open it again.
    dismissed: Option<Point<Pixels>>,
    /// The canvases the settings are for.
    pub(super) target: CanvasTarget,
    remembered: [Remembered; 2],
    /// Stinger was chosen and a canvas has none ready yet.
    wants_stinger: bool,
    /// The rate the next folder is read at, a place in [`RATES`].
    rate: usize,
    /// A stinger's images are being read.
    reading: bool,
    refused: Option<Number>,
    notice: Option<SharedString>,
    fields: [NumberField; 3],
    pub(super) motion: MotionPart,
    pub(super) focus: PanelFocus,
    /// The focus leaving the fields, watched from the first render on,
    /// which has the window.
    leaving: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl TransitionPanel {
    /// Closed settings of the transitions of `service`, its stingers read
    /// by `stingers`; without them Stinger is not offered.
    pub(super) fn new(
        service: Arc<StudioService>,
        stingers: Option<Arc<StudioStingers>>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        cx.bind_keys([KeyBinding::new(
            "escape",
            CloseTransitionSettings,
            Some(KEY_CONTEXT),
        )]);
        let mut subscriptions = vec![cx.observe_global::<Locale>(Self::relabel)];
        let language = locale::language(cx);
        let fields = Number::ALL.map(|number| {
            let name = text(number.label(), language);
            let input = cx.new(|cx| TextInput::plain("", name, NUMBER_BYTES, cx));
            subscriptions.push(cx.subscribe(
                &input,
                move |panel, _, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Submitted => panel.commit(number, cx),
                    TextInputEvent::Changed => panel.accept(number, cx),
                    // The panel's own Escape comes first.
                    TextInputEvent::Cancelled => {}
                },
            ));
            NumberField {
                input,
                written: None,
            }
        });
        let name = text(Key::MotionCurve, language);
        let curve = cx.new(|cx| TextInput::plain("", name, CURVE_BYTES, cx));
        subscriptions.push(cx.subscribe(
            &curve,
            |panel, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submitted => panel.commit_curve(cx),
                TextInputEvent::Changed => panel.accept_curve(cx),
                TextInputEvent::Cancelled => {}
            },
        ));
        let motion = MotionPart::new(curve, cx);
        let stop = || cx.focus_handle().tab_stop(true);
        let focus = PanelFocus {
            opener: stop(),
            target: stop(),
            kind: stop(),
            direction: stop(),
            folder: stop(),
            rate: stop(),
        };
        let mut panel = Self {
            service,
            stingers,
            shown: Shown::Closed,
            dismissed: None,
            target: CanvasTarget::Both,
            remembered: [Remembered {
                ms: Transition::DEFAULT.duration_ms(),
                direction: WipeDirection::default(),
                motion: Motion::default(),
                curve: Bezier::DEFAULT,
            }; 2],
            wants_stinger: false,
            rate: FIRST_RATE,
            reading: false,
            refused: None,
            notice: None,
            fields,
            motion,
            focus,
            leaving: Vec::new(),
            _subscriptions: subscriptions,
        };
        panel.sync(cx);
        panel
    }

    /// Whether the panel is shown.
    pub(super) const fn is_open(&self) -> bool {
        !matches!(self.shown, Shown::Closed)
    }

    /// Open the panel, or close it. Opening keeps why a read that ended
    /// while it was closed failed.
    pub(super) fn toggle(&mut self, cx: &mut Context<'_, Self>) {
        self.shown = if self.is_open() {
            self.start_over();
            Shown::Closed
        } else {
            Shown::Opening
        };
        self.sync(cx);
    }

    /// The button was pressed: open the panel or close it, unless this
    /// same press closed it already.
    pub(super) fn press_opener(&mut self, event: &ClickEvent, cx: &mut Context<'_, Self>) {
        let dismissed = self.dismissed.take();
        if let ClickEvent::Mouse(click) = event {
            if dismissed == Some(click.down.position) {
                return;
            }
        }
        self.toggle(cx);
    }

    /// A press outside the panel, at `position`: take the numbers typed,
    /// as leaving their fields does, and close it.
    fn dismiss(&mut self, position: Point<Pixels>, cx: &mut Context<'_, Self>) {
        if self.motion.listing.get() {
            // On the list of a drop-down, or beside it: it closes alone.
            return;
        }
        self.leave_curve(cx);
        for number in Number::ALL {
            self.leave(number, cx);
        }
        self.dismissed = Some(position);
        self.shown = Shown::Closed;
        self.start_over();
        self.sync(cx);
    }

    /// Forget what was typed, refused and said.
    fn start_over(&mut self) {
        self.notice = None;
        self.refused = None;
        self.wants_stinger = false;
        self.motion.start_over();
        self.fill_again();
    }

    /// Fill every field at the next [`sync`](Self::sync), typed in or not.
    fn fill_again(&mut self) {
        for field in &mut self.fields {
            field.written = None;
        }
    }

    /// The field of `number`.
    pub(super) const fn input(&self, number: Number) -> &Entity<TextInput> {
        &self.fields[number.index()].input
    }

    /// The canvas whose settings are shown.
    const fn first(&self) -> StudioCanvas {
        first_of(self.target)
    }

    fn current(&self) -> Transition {
        self.transition_on(self.first())
    }

    /// The kind the panel shows: the canvas's, or Stinger while it asks
    /// for a folder.
    pub(super) fn kind(&self) -> TransitionKind {
        if self.wants_stinger {
            TransitionKind::Stinger
        } else {
            self.current().kind()
        }
    }

    fn kinds(&self) -> &'static [TransitionKind] {
        if self.stingers.is_some() && self.pair().is_none() {
            &KINDS
        } else {
            &KINDS[..KINDS.len() - 1]
        }
    }

    /// The stinger chosen for the canvas shown.
    fn stinger(&self) -> Option<StingerSettings> {
        self.stingers.as_ref()?.settings(self.first())
    }

    /// The studio, the choice of canvases or the language changed: fill
    /// the fields the user is not typing in.
    pub(super) fn sync(&mut self, cx: &mut Context<'_, Self>) {
        for canvas in StudioCanvas::ALL {
            let transition = self.transition_on(canvas);
            let remembered = &mut self.remembered[canvas_index(canvas)];
            if matches!(
                transition.kind(),
                TransitionKind::Fade | TransitionKind::Wipe | TransitionKind::Motion
            ) {
                remembered.ms = transition.duration_ms();
            }
            if let Some(direction) = transition.wipe_direction() {
                remembered.direction = direction;
            }
            if let Some(motion) = transition.motion_settings() {
                remembered.motion = motion;
                if let Easing::Curve(curve) = motion.easing {
                    remembered.curve = curve;
                }
            }
        }
        for number in Number::ALL {
            let fresh = self.value(number).map_or_default(|ms| ms.to_string());
            let state = if self.reading {
                FieldState::Disabled
            } else if self.refused == Some(number) {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            let field = &mut self.fields[number.index()];
            let typing = field
                .written
                .as_ref()
                .is_some_and(|written| field.input.read(cx).text() != written);
            field.input.update(cx, |input, cx| {
                if !typing {
                    input.set_text(&fresh, cx);
                }
                input.set_state(state, cx);
            });
            if !typing {
                field.written = Some(fresh);
            }
        }
        self.sync_motion(cx);
        cx.notify();
    }

    fn relabel(&mut self, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        for number in Number::ALL {
            let name = text(number.label(), language);
            self.input(number)
                .update(cx, |input, cx| input.set_labels("", name, cx));
        }
        let name = text(Key::MotionCurve, language);
        self.motion
            .curve
            .update(cx, |input, cx| input.set_labels("", name, cx));
        self.sync(cx);
    }

    /// The value of `number` now.
    fn value(&self, number: Number) -> Option<u32> {
        match number {
            Number::Duration => Some(self.remembered[canvas_index(self.first())].ms),
            Number::CutPoint => self.stinger().map(|stinger| stinger.cut_ms()),
            Number::Delay => Some(self.motion_shown().delay_ms),
        }
    }

    /// The least and the most `number` takes.
    fn range(&self, number: Number) -> (u32, u32) {
        match number {
            Number::Duration => (Transition::MIN_MS, Transition::MAX_MS),
            Number::CutPoint => (0, self.last_cut()),
            Number::Delay => (0, Motion::MAX_DELAY_MS),
        }
    }

    /// The latest cut point every stinger the chosen canvases play takes.
    fn last_cut(&self) -> u32 {
        let Some(stingers) = &self.stingers else {
            return 0;
        };
        self.target
            .canvases()
            .filter(|canvas| self.plays_stinger(*canvas))
            .filter_map(|canvas| {
                let length = self.service.transition_for(canvas).duration_ms();
                Some(stingers.settings(canvas)?.last_cut_ms(length))
            })
            .min()
            .unwrap_or_default()
    }

    /// Whether the transition of `canvas` is a stinger, read or not.
    fn plays_stinger(&self, canvas: StudioCanvas) -> bool {
        self.service.transition_for(canvas).kind() == TransitionKind::Stinger
    }

    /// The settings are for `target` from now on.
    fn set_target(&mut self, target: CanvasTarget, cx: &mut Context<'_, Self>) {
        if self.target != target {
            self.target = target;
            self.start_over();
            self.sync(cx);
        }
    }

    /// Use `kind` on the chosen canvases, with the duration and the
    /// direction the canvas shown last had.
    fn set_kind(&mut self, kind: TransitionKind, cx: &mut Context<'_, Self>) {
        if self.reading {
            return;
        }
        self.start_over();
        if kind == TransitionKind::Stinger {
            let Some(stingers) = self.stingers.clone() else {
                return;
            };
            self.wants_stinger = !stingers.play(self.target);
            if self.wants_stinger {
                // Chosen in the last run and not read, or not yet: its
                // drive may be back.
                self.read_again(
                    |canvas| !stingers.is_ready(canvas),
                    |stinger| Ok(stinger.clone()),
                    cx,
                );
                return;
            }
        } else {
            let Remembered { ms, direction, .. } = self.remembered[canvas_index(self.first())];
            self.use_timed(kind, ms, direction, cx);
        }
        self.sync(cx);
    }

    /// Give the chosen canvases a cut, a fade, a wipe or a motion.
    fn use_timed(
        &mut self,
        kind: TransitionKind,
        ms: u32,
        direction: WipeDirection,
        cx: &mut Context<'_, Self>,
    ) {
        let made = match kind {
            TransitionKind::Wipe => Transition::wipe_toward(direction, ms),
            TransitionKind::Motion => Transition::motion(ms, self.motion_shown()),
            _ => Transition::new(kind, ms),
        };
        match made {
            Ok(transition) => self.use_transition(transition, cx),
            Err(error) => self.notice = Some(refusal(error, locale::language(cx)).into()),
        }
    }

    fn set_direction(&mut self, direction: WipeDirection, cx: &mut Context<'_, Self>) {
        let ms = self.remembered[canvas_index(self.first())].ms;
        self.use_timed(TransitionKind::Wipe, ms, direction, cx);
        self.sync(cx);
    }

    /// The text of `number` changed: it is no longer the one refused.
    fn accept(&mut self, number: Number, cx: &mut Context<'_, Self>) {
        if self.refused == Some(number) {
            self.refused = None;
            self.input(number)
                .update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
            cx.notify();
        }
    }

    /// Take the number typed in the field of `number`.
    fn commit(&mut self, number: Number, cx: &mut Context<'_, Self>) {
        let (min, max) = self.range(number);
        let typed = parse_ms(self.input(number).read(cx).text());
        if let Some(ms) = typed.filter(|ms| (min..=max).contains(ms)) {
            self.refused = None;
            self.fields[number.index()].written = None;
            self.set_number(number, ms, cx);
        } else {
            self.refused = Some(number);
            self.sync(cx);
        }
    }

    fn set_number(&mut self, number: Number, ms: u32, cx: &mut Context<'_, Self>) {
        if self.reading || self.value(number) == Some(ms) {
            self.sync(cx);
            return;
        }
        match number {
            Number::Duration => {
                let direction = self.remembered[canvas_index(self.first())].direction;
                self.use_timed(self.kind(), ms, direction, cx);
                self.sync(cx);
            }
            Number::Delay => self.set_motion(|motion| motion.delay_ms = ms, cx),
            Number::CutPoint => {
                let service = Arc::clone(&self.service);
                self.read_again(
                    |canvas| service.transition_for(canvas).kind() == TransitionKind::Stinger,
                    |stinger| Ok(stinger.cutting_at(ms)),
                    cx,
                );
            }
        }
    }

    /// Whether `number`'s field holds something typed and not taken.
    fn is_typed(&self, number: Number, cx: &Context<'_, Self>) -> bool {
        let field = &self.fields[number.index()];
        field
            .written
            .as_ref()
            .is_some_and(|written| field.input.read(cx).text() != written)
    }

    /// The focus left the field of `number`: take what was typed there,
    /// or put its number back when it is not one it takes.
    fn leave(&mut self, number: Number, cx: &mut Context<'_, Self>) {
        if !self.is_open() || !self.is_typed(number, cx) {
            return;
        }
        self.commit(number, cx);
        if self.refused == Some(number) {
            self.put_back(number, cx);
        }
    }

    fn put_back(&mut self, number: Number, cx: &mut Context<'_, Self>) {
        self.refused = None;
        self.fields[number.index()].written = None;
        self.sync(cx);
    }

    /// An arrow key in the field of `number`.
    fn step_number(&mut self, number: Number, up: bool, large: bool, cx: &mut Context<'_, Self>) {
        let Some(now) = self.value(number).filter(|_| !self.reading) else {
            return;
        };
        let (min, max) = self.range(number);
        let by = step(large);
        let next = if up {
            now.saturating_add(by)
        } else {
            now.saturating_sub(by)
        };
        // The field shows the new number even while it has the focus.
        self.refused = None;
        self.fields[number.index()].written = None;
        self.set_number(number, next.clamp(min, max), cx);
    }

    /// Escape: put back the number being typed, or close the panel and
    /// give the focus back to its button.
    fn escape(
        &mut self,
        _: &CloseTransitionSettings,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let typing = Number::ALL.into_iter().find(|number| {
            self.is_typed(*number, cx) && self.input(*number).focus_handle(cx).is_focused(window)
        });
        if let Some(number) = typing {
            self.put_back(number, cx);
            return;
        }
        if self.is_curve_typed(cx) && self.motion.curve.focus_handle(cx).is_focused(window) {
            self.motion.start_over();
            self.sync(cx);
            return;
        }
        self.shown = Shown::Closed;
        self.start_over();
        window.focus(&self.focus.opener, cx);
        self.sync(cx);
    }

    /// Ask for the folder of the chosen canvases' stinger and read it.
    fn choose_folder(&mut self, cx: &mut Context<'_, Self>) {
        let Some(stingers) = self.stingers.clone().filter(|_| !self.reading) else {
            return;
        };
        let target = self.target;
        let prompt = text(Key::FolderPrompt, locale::language(cx));
        let picked = pick_path(OpenRequest::folder(prompt), cx);
        cx.spawn(async move |this, cx| {
            let folder = match picked.await {
                Picked::Chosen(folder) => folder,
                Picked::Cancelled => return,
                Picked::Failed => {
                    let _ = this.update(cx, |panel, cx| {
                        let said = text(Key::SlideshowNoDialog, locale::language(cx));
                        panel.notice = Some(said.into());
                        cx.notify();
                    });
                    return;
                }
            };
            let _ = this.update(cx, |panel, cx| {
                let fps = rate(RATES[panel.shown_rate()]);
                panel.read(move || stingers.choose(target, &folder, fps), cx);
            });
        })
        .detach();
    }

    /// The place in [`RATES`] of the rate shown: the stinger's, or the
    /// one the next folder is read at.
    fn shown_rate(&self) -> usize {
        self.stinger()
            .and_then(|stinger| {
                RATES
                    .iter()
                    .position(|fps| rate(*fps) == stinger.frame_rate())
            })
            .unwrap_or(self.rate)
    }

    /// Play the stinger at the rate at `index` of [`RATES`], the cut on
    /// the same image; before a folder is chosen, read it at that rate.
    fn set_rate(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(fps) = RATES.get(index).copied().filter(|_| !self.reading) else {
            return;
        };
        self.rate = index;
        let service = Arc::clone(&self.service);
        // One shown and not read yet is not its canvas's transition.
        let wanted = self.wants_stinger;
        self.read_again(
            |canvas| wanted || service.transition_for(canvas).kind() == TransitionKind::Stinger,
            |stinger| stinger.at_rate(rate(fps)),
            cx,
        );
    }

    /// Read again, as `change` makes them, the stingers of the chosen
    /// canvases `which` picks, each canvas its own.
    fn read_again(
        &mut self,
        which: impl Fn(StudioCanvas) -> bool,
        change: impl Fn(&StingerSettings) -> Result<StingerSettings, StudioError>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(stingers) = self.stingers.clone() else {
            return;
        };
        let mut jobs: Vec<(CanvasTarget, StingerSettings)> = Vec::new();
        for canvas in self.target.canvases() {
            if !which(canvas) {
                continue;
            }
            let changed = stingers.settings(canvas).map(|stinger| change(&stinger));
            let Some(Ok(changed)) = changed else {
                continue;
            };
            match jobs.first_mut() {
                // One read for the stinger both canvases share.
                Some((target, first)) if *first == changed => *target = CanvasTarget::Both,
                _ => jobs.push((CanvasTarget::One(canvas), changed)),
            }
        }
        if jobs.is_empty() {
            self.sync(cx);
            return;
        }
        self.read(
            move || {
                jobs.iter()
                    .try_for_each(|(target, stinger)| stingers.set(*target, stinger))
            },
            cx,
        );
    }

    /// Run `read`, which blocks on the disk, on the background executor,
    /// the settings waiting for it.
    fn read(
        &mut self,
        read: impl FnOnce() -> Result<(), StingerError> + Send + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        self.reading = true;
        self.notice = None;
        self.sync(cx);
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { read() }).await;
            let _ = this.update(cx, |panel, cx| {
                panel.reading = false;
                match result {
                    // A chosen canvas may still have no folder.
                    Ok(()) => {
                        panel.wants_stinger &= panel
                            .target
                            .canvases()
                            .any(|canvas| !panel.plays_stinger(canvas));
                    }
                    Err(error) => {
                        let said = stinger_refusal(&error, locale::language(cx));
                        panel.notice = Some(said.into());
                    }
                }
                panel.fill_again();
                panel.sync(cx);
            });
        })
        .detach();
    }

    /// Watch the focus leaving the fields.
    fn wire_window(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.leaving.is_empty() {
            return;
        }
        for number in Number::ALL {
            let focus = self.input(number).focus_handle(cx);
            let left = cx.on_focus_out(&focus, window, move |panel, _, _, cx| {
                panel.leave(number, cx);
            });
            self.leaving.push(left);
        }
        let focus = self.motion.curve.focus_handle(cx);
        let left = cx.on_focus_out(&focus, window, |panel, _, _, cx| panel.leave_curve(cx));
        self.leaving.push(left);
    }

    /// What the panel says under its controls, and whether it is a
    /// problem.
    pub(super) fn said(&self, language: Language) -> Option<(SharedString, bool)> {
        if self.reading {
            return Some((text(Key::StudioStingerReading, language).into(), false));
        }
        if let Some(notice) = &self.notice {
            return Some((notice.clone(), true));
        }
        if let Some(said) = self.drawn_as_a_cut(self.target, language) {
            return Some((said, true));
        }
        if !self.shows_stinger() {
            return None;
        }
        self.stingers.as_ref()?;
        (self.wants_stinger || self.stinger().is_none())
            .then(|| (text(Key::StudioStingerNone, language).into(), false))
    }

    /// Why the stinger of one of the `target` canvases is drawn as a cut:
    /// it is that canvas's transition and could not be read.
    fn drawn_as_a_cut(&self, target: CanvasTarget, language: Language) -> Option<SharedString> {
        let stingers = self.stingers.as_ref()?;
        let reason = target
            .canvases()
            .filter(|canvas| self.plays_stinger(*canvas))
            .find_map(|canvas| stingers.problem(canvas))?;
        Some(because(Key::StudioStingerNotReady, &reason, language).into())
    }

    /// The problem said while the panel, which says it otherwise,
    /// is closed: a read that failed since, or a stinger drawn as a cut.
    pub(super) fn trouble(&self, language: Language) -> Option<SharedString> {
        if self.is_open() {
            return None;
        }
        self.notice
            .clone()
            .or_else(|| self.drawn_as_a_cut(CanvasTarget::Both, language))
    }
}
