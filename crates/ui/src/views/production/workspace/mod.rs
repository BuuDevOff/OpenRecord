//! The Production workspace (ADR-0041, `TASK.md` 11.5): resizable splits,
//! folded panels, the mixer's dock, preview only and saved layouts, and
//! how they are kept between sessions.
//!
//! [`Workspace`] holds the layout the user asked for; [`model`] fits it
//! to the room the window gives each time the tab is drawn, so a narrow
//! window never changes what is saved. Every change is saved once the
//! layout stays unchanged for [`SAVE_DELAY`], on the background executor:
//! a drag writes the file once, after the pointer stops.

mod buttons;
mod menu;
pub(super) mod model;
mod stage_host;
#[cfg(test)]
mod window_tests;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{prelude::*, App, Context, Entity, FocusHandle, Task, Window};
use openrecord_application::ports::workspace::{
    MixerDock, Motion, SavedLayout, WorkspaceLayout, WorkspaceState, MAX_SAVED_LAYOUTS, MIXER_MAX,
    MIXER_MIN, RAIL_MAX, RAIL_MIN,
};

pub(super) use self::buttons::LayoutBar;
pub(super) use self::menu::{LayoutMenu, MenuCommand};
use self::model::Arrangement;
pub(super) use self::stage_host::StageHost;
use super::ProductionView;
use crate::components::{
    splitter_drag_value, Grows, OnChange, SplitterAxis, SplitterInput, SplitterValue,
};
use crate::services::UiServices;

/// How long the layout must stay unchanged before it is saved.
pub(super) const SAVE_DELAY: Duration = Duration::from_millis(400);

/// The three splitters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Handle {
    /// Between the left rail and the preview.
    Left,
    /// Between the preview and the right rail.
    Right,
    /// Above the mixer, in either dock.
    Mixer,
}

impl Handle {
    /// Which way the bar runs.
    pub(super) fn axis(self) -> SplitterAxis {
        match self {
            Self::Left | Self::Right => SplitterAxis::Vertical,
            Self::Mixer => SplitterAxis::Horizontal,
        }
    }

    /// Which way the bar moves to make its pane larger: the left rail is
    /// before its bar, the right rail and the mixer after theirs.
    pub(super) fn grows(self) -> Grows {
        match self {
            Self::Left => Grows::Forward,
            Self::Right | Self::Mixer => Grows::Backward,
        }
    }

    /// Its place in arrays of the three splitters.
    pub(super) fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
            Self::Mixer => 2,
        }
    }

    /// Element id, which headless tests find the bar by.
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Left => "splitter-left",
            Self::Right => "splitter-right",
            Self::Mixer => "splitter-mixer",
        }
    }

    /// Accessible name.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Left => "Resize the scenes and sources panel",
            Self::Right => "Resize the channels panel",
            Self::Mixer => "Resize the audio mixer",
        }
    }
}

/// A splitter drag: where the pointer pressed and the size then.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Drag {
    /// The splitter dragged.
    pub(super) handle: Handle,
    /// The pointer's coordinate along the axis at the press.
    pub(super) from: f32,
    /// The pane's size and limits at the press.
    pub(super) start: SplitterValue,
}

/// The callbacks of the three splitters, built once: drawing a splitter
/// allocates no closure.
pub(super) struct Inputs {
    pub(super) left: OnChange<SplitterInput>,
    pub(super) right: OnChange<SplitterInput>,
    pub(super) mixer: OnChange<SplitterInput>,
}

impl Inputs {
    fn new(cx: &mut Context<'_, ProductionView>) -> Self {
        let make = |handle: Handle| -> OnChange<SplitterInput> {
            let view = cx.weak_entity();
            Rc::new(move |input, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| view.on_splitter(handle, input, cx));
            })
        };
        Self {
            left: make(Handle::Left),
            right: make(Handle::Right),
            mixer: make(Handle::Mixer),
        }
    }

    pub(super) fn of(&self, handle: Handle) -> &OnChange<SplitterInput> {
        match handle {
            Handle::Left => &self.left,
            Handle::Right => &self.right,
            Handle::Mixer => &self.mixer,
        }
    }
}

/// The focus handles of the workspace's controls.
pub(super) struct WorkspaceFocus {
    /// The splitters, tab stops.
    pub(super) left: FocusHandle,
    pub(super) right: FocusHandle,
    pub(super) mixer: FocusHandle,
    /// The layout buttons of the transport bar, tab stops.
    pub(super) left_button: FocusHandle,
    pub(super) right_button: FocusHandle,
    pub(super) preview_button: FocusHandle,
    pub(super) layout_button: FocusHandle,
    /// The open layout menu.
    pub(super) menu: FocusHandle,
}

impl WorkspaceFocus {
    fn new(cx: &mut App) -> Self {
        let stop = |cx: &mut App| cx.focus_handle().tab_stop(true);
        Self {
            left: stop(cx),
            right: stop(cx),
            mixer: stop(cx),
            left_button: stop(cx),
            right_button: stop(cx),
            preview_button: stop(cx),
            layout_button: stop(cx),
            menu: cx.focus_handle(),
        }
    }

    pub(super) fn splitter(&self, handle: Handle) -> &FocusHandle {
        match handle {
            Handle::Left => &self.left,
            Handle::Right => &self.right,
            Handle::Mixer => &self.mixer,
        }
    }
}

/// The workspace's state in the Production view.
pub(super) struct Workspace {
    /// The layout asked for and the saved layouts.
    pub(super) state: WorkspaceState,
    /// A splitter drag that runs.
    pub(super) drag: Option<Drag>,
    /// Where the parts went at the last layout, for the splitters'
    /// values. Set while the tab is laid out.
    pub(super) arranged: Rc<Cell<Option<Arrangement>>>,
    pub(super) focus: WorkspaceFocus,
    pub(super) inputs: Inputs,
    /// The open layout menu.
    pub(super) menu: Option<LayoutMenu>,
    /// The layout buttons of the transport bar, a cached view.
    pub(super) bar: Entity<LayoutBar>,
    /// The view the preview stage is embedded through.
    pub(super) stage_host: Entity<StageHost>,
    /// Changes made to the layout, counted.
    edits: u64,
    /// The count of changes last saved.
    saved_edits: u64,
    /// The delayed save of the latest change; a new change replaces it.
    save_task: Option<Task<()>>,
}

impl Workspace {
    /// The workspace of a new Production view: the saved state, read from
    /// memory (the store read its file when it was opened).
    pub(super) fn new(stage_host: Entity<StageHost>, cx: &mut Context<'_, ProductionView>) -> Self {
        let production = cx.weak_entity();
        let bar = cx.new(|_| LayoutBar::new(production));
        let state = cx
            .try_global::<UiServices>()
            .and_then(|services| services.workspace.load().ok())
            .filter(WorkspaceState::is_valid)
            .unwrap_or_default();
        apply_motion(state.display.motion, cx);
        Self {
            state,
            drag: None,
            arranged: Rc::new(Cell::new(None)),
            focus: WorkspaceFocus::new(cx),
            inputs: Inputs::new(cx),
            menu: None,
            bar,
            stage_host,
            edits: 0,
            saved_edits: 0,
            save_task: None,
        }
    }

    /// The layout asked for.
    pub(super) fn layout(&self) -> WorkspaceLayout {
        self.state.layout
    }

    /// The size and limits of the pane `handle` sizes, as last laid out;
    /// `None` when it is not shown.
    pub(super) fn splitter_value(&self, handle: Handle) -> Option<SplitterValue> {
        splitter_value(&self.arranged.get()?, handle)
    }

    /// Ask for `size` for the pane `handle` sizes. Returns whether the
    /// layout changed.
    pub(super) fn resize(&mut self, handle: Handle, size: f32) -> bool {
        let layout = &mut self.state.layout;
        let (field, min, max) = match handle {
            Handle::Left => (&mut layout.left_rail, RAIL_MIN, RAIL_MAX),
            Handle::Right => (&mut layout.right_rail, RAIL_MIN, RAIL_MAX),
            Handle::Mixer => (&mut layout.mixer, MIXER_MIN, MIXER_MAX),
        };
        let size = whole_pixels(size, min, max);
        if *field == size {
            return false;
        }
        *field = size;
        true
    }

    /// Change the layout with `change`. Returns whether it changed.
    pub(super) fn change(&mut self, change: impl FnOnce(&mut WorkspaceLayout)) -> bool {
        let before = self.state.layout;
        change(&mut self.state.layout);
        self.state.layout != before
    }

    /// Save the current layout under the first free name "Layout N". With
    /// [`MAX_SAVED_LAYOUTS`] saved already, the oldest one makes room.
    pub(super) fn save_current(&mut self) {
        if self.state.saved.len() >= MAX_SAVED_LAYOUTS {
            self.state.saved.remove(0);
        }
        let name = next_layout_name(&self.state.saved);
        let layout = WorkspaceLayout {
            preview_only: false,
            ..self.state.layout
        };
        self.state.saved.push(SavedLayout { name, layout });
    }

    /// Show the saved layout at `index`. Returns whether the layout
    /// changed.
    pub(super) fn apply(&mut self, index: usize) -> bool {
        let Some(saved) = self.state.saved.get(index) else {
            return false;
        };
        let layout = saved.layout;
        self.change(|current| *current = layout)
    }
}

/// The size and limits of the pane `handle` sizes in `arranged`; `None`
/// when that pane is not shown, or cannot be resized (a folded mixer).
pub(super) fn splitter_value(arranged: &Arrangement, handle: Handle) -> Option<SplitterValue> {
    let defaults = WorkspaceLayout::DEFAULT;
    let rail = |shown: Option<f32>, default: u16| {
        shown.map(|value| SplitterValue {
            value,
            min: f32::from(RAIL_MIN),
            max: f32::from(RAIL_MAX),
            default: f32::from(default),
        })
    };
    match handle {
        Handle::Left => rail(arranged.left, defaults.left_rail),
        Handle::Right => rail(arranged.right, defaults.right_rail),
        Handle::Mixer => arranged.mixer.open_height().map(|value| SplitterValue {
            value,
            min: f32::from(MIXER_MIN),
            max: arranged.mixer_max,
            default: f32::from(defaults.mixer).min(arranged.mixer_max),
        }),
    }
}

/// `size` in whole pixels within `min..=max`.
fn whole_pixels(size: f32, min: u16, max: u16) -> u16 {
    if !size.is_finite() {
        return min;
    }
    let rounded = size.round().clamp(f32::from(min), f32::from(max));
    // Within u16 limits after the clamp; the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = rounded as u16;
    whole
}

/// Tell GPUI whether to reduce motion. Its animations and springs then
/// draw their end state at once, and the pointer light stays off.
fn apply_motion(motion: Motion, cx: &mut App) {
    cx.set_reduce_motion(motion == Motion::Reduced);
}

/// "Layout N" with the smallest N no saved layout uses. One of the first
/// `saved.len() + 1` numbers is always free.
fn next_layout_name(saved: &[SavedLayout]) -> String {
    (1..=saved.len() + 1)
        .map(|n| format!("Layout {n}"))
        .find(|name| saved.iter().all(|saved| &saved.name != name))
        .unwrap_or_else(|| "Layout".to_owned())
}

impl ProductionView {
    /// A splitter reported `input`.
    pub(super) fn on_splitter(
        &mut self,
        handle: Handle,
        input: SplitterInput,
        cx: &mut Context<'_, Self>,
    ) {
        match input {
            SplitterInput::Press(at) => {
                let Some(start) = self.workspace.splitter_value(handle) else {
                    return;
                };
                self.workspace.drag = Some(Drag {
                    handle,
                    from: at,
                    start,
                });
                // Draws the bar lit and starts following the pointer.
                self.request_redraw(cx);
            }
            SplitterInput::Drag(at) => {
                let Some(drag) = self.workspace.drag.filter(|drag| drag.handle == handle) else {
                    return;
                };
                let size = splitter_drag_value(drag.start, drag.from, at, handle.grows());
                if self.workspace.resize(handle, size) {
                    self.workspace_changed(cx);
                }
            }
            SplitterInput::Release => {
                if self.workspace.drag.take().is_some() {
                    self.request_redraw(cx);
                }
            }
            SplitterInput::Set(size) => {
                if self.workspace.resize(handle, size) {
                    self.workspace_changed(cx);
                }
            }
        }
    }

    /// The layout changed: draw it, and save it once it stays unchanged.
    pub(super) fn workspace_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.workspace.edits += 1;
        self.redraw_workspace(cx);
        self.schedule_workspace_save(cx);
    }

    /// Redraw the tab and the layout buttons, which are drawn from their
    /// cache unless they are notified.
    pub(super) fn redraw_workspace(&mut self, cx: &mut Context<'_, Self>) {
        self.request_redraw(cx);
        self.workspace.bar.update(cx, |_, cx| cx.notify());
    }

    /// Change the layout with `change`, then draw and save it if it changed.
    pub(super) fn change_layout(
        &mut self,
        change: impl FnOnce(&mut WorkspaceLayout),
        cx: &mut Context<'_, Self>,
    ) {
        if self.workspace.change(change) {
            self.workspace_changed(cx);
        }
    }

    /// Fold or unfold the left rail.
    pub(super) fn toggle_left_rail(&mut self, cx: &mut Context<'_, Self>) {
        self.change_layout(
            |layout| {
                layout.preview_only = false;
                layout.collapsed.left_rail = !layout.collapsed.left_rail;
            },
            cx,
        );
    }

    /// Fold or unfold the right rail.
    pub(super) fn toggle_right_rail(&mut self, cx: &mut Context<'_, Self>) {
        self.change_layout(
            |layout| {
                layout.preview_only = false;
                layout.collapsed.right_rail = !layout.collapsed.right_rail;
            },
            cx,
        );
    }

    /// Fold the mixer to its header, or open it.
    pub(super) fn toggle_mixer(&mut self, cx: &mut Context<'_, Self>) {
        self.change_layout(
            |layout| layout.collapsed.mixer = !layout.collapsed.mixer,
            cx,
        );
    }

    /// Move the mixer to the other dock.
    pub(super) fn toggle_mixer_dock(&mut self, cx: &mut Context<'_, Self>) {
        self.change_layout(
            |layout| {
                layout.mixer_dock = match layout.mixer_dock {
                    MixerDock::Bottom => MixerDock::Right,
                    MixerDock::Right => MixerDock::Bottom,
                };
                if layout.mixer_dock == MixerDock::Right {
                    // The mixer goes with the right rail: show it.
                    layout.collapsed.right_rail = false;
                }
            },
            cx,
        );
    }

    /// Show the preview alone, or the whole workspace again.
    pub(super) fn toggle_preview_only(&mut self, cx: &mut Context<'_, Self>) {
        self.workspace.menu = None;
        self.workspace.drag = None;
        self.change_layout(|layout| layout.preview_only = !layout.preview_only, cx);
    }

    /// Leave preview only. Returns whether it was on.
    pub(super) fn leave_preview_only(&mut self, cx: &mut Context<'_, Self>) -> bool {
        if !self.workspace.layout().preview_only {
            return false;
        }
        self.change_layout(|layout| layout.preview_only = false, cx);
        true
    }

    /// Run a command of the layout menu, and close it.
    pub(super) fn run_layout_command(
        &mut self,
        command: MenuCommand,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.close_layout_menu(window, cx);
        match command {
            MenuCommand::Reset => {
                self.change_layout(|layout| *layout = WorkspaceLayout::DEFAULT, cx);
            }
            MenuCommand::Save => {
                self.workspace.save_current();
                self.workspace_changed(cx);
            }
            MenuCommand::Apply(index) => {
                if self.workspace.apply(index) {
                    self.workspace_changed(cx);
                }
            }
            MenuCommand::LeftRail => self.toggle_left_rail(cx),
            MenuCommand::RightRail => self.toggle_right_rail(cx),
            MenuCommand::Dock => self.toggle_mixer_dock(cx),
        }
    }

    /// Show `layout` in place of the current one, as a preset of Settings
    /// asks; it is saved like any other change.
    pub(crate) fn apply_layout(&mut self, layout: WorkspaceLayout, cx: &mut Context<'_, Self>) {
        self.workspace.menu = None;
        self.workspace.drag = None;
        self.change_layout(|current| *current = layout, cx);
    }

    /// How much the interface moves, as the workspace keeps it.
    pub(crate) fn motion(&self) -> Motion {
        self.workspace.state.display.motion
    }

    /// Set how much the interface moves: applied to every window at once,
    /// and saved with the layout.
    pub(crate) fn set_motion(&mut self, motion: Motion, cx: &mut Context<'_, Self>) {
        if self.workspace.state.display.motion == motion {
            return;
        }
        self.workspace.state.display.motion = motion;
        apply_motion(motion, cx);
        self.workspace.edits += 1;
        self.schedule_workspace_save(cx);
    }

    /// Save on this thread a change whose delayed save has not finished,
    /// as the view goes away. A failure has nowhere left to be shown.
    pub(super) fn save_workspace_now(&mut self, cx: &App) {
        let workspace = &mut self.workspace;
        if workspace.saved_edits == workspace.edits {
            return;
        }
        workspace.save_task = None;
        if let Some(services) = cx.try_global::<UiServices>() {
            let _ = services.workspace.save(&workspace.state);
        }
        workspace.saved_edits = workspace.edits;
    }

    /// Save the workspace once it stays unchanged for [`SAVE_DELAY`], on
    /// the background executor: the store syncs the disk.
    fn schedule_workspace_save(&mut self, cx: &mut Context<'_, Self>) {
        let Some(store) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.workspace))
        else {
            return;
        };
        self.workspace.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let Ok((edit, state)) = this.update(cx, |view, _| {
                (view.workspace.edits, view.workspace.state.clone())
            }) else {
                return;
            };
            let saved = cx
                .background_executor()
                .spawn(async move { store.save(&state) })
                .await;
            if saved.is_ok() {
                let _ = this.update(cx, |view, _| {
                    let workspace = &mut view.workspace;
                    workspace.saved_edits = workspace.saved_edits.max(edit);
                });
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::workspace::CollapsedPanels;

    use super::model::{arrange, MixerPlace, MixerShown};
    use super::*;

    #[test]
    fn sizes_are_saved_in_whole_pixels_within_their_limits() {
        assert_eq!(whole_pixels(240.4, RAIL_MIN, RAIL_MAX), 240);
        assert_eq!(whole_pixels(240.6, RAIL_MIN, RAIL_MAX), 241);
        assert_eq!(whole_pixels(12.0, RAIL_MIN, RAIL_MAX), RAIL_MIN);
        assert_eq!(whole_pixels(9_000.0, MIXER_MIN, MIXER_MAX), MIXER_MAX);
        assert_eq!(whole_pixels(f32::NAN, MIXER_MIN, MIXER_MAX), MIXER_MIN);
    }

    #[test]
    fn saved_layouts_take_the_first_free_name() {
        let saved = |name: &str| SavedLayout {
            name: name.to_owned(),
            layout: WorkspaceLayout::DEFAULT,
        };
        assert_eq!(next_layout_name(&[]), "Layout 1");
        assert_eq!(
            next_layout_name(&[saved("Layout 1"), saved("Layout 3")]),
            "Layout 2"
        );
    }

    #[test]
    fn the_mixer_splitter_reads_the_open_height_and_its_column_limit() {
        let arranged = arrange(&WorkspaceLayout::DEFAULT, 1_406.0, 700.0);
        assert_eq!(arranged.mixer, MixerPlace::Bottom(MixerShown::Open(160.0)));
        let folded = arrange(
            &WorkspaceLayout {
                collapsed: CollapsedPanels {
                    mixer: true,
                    ..CollapsedPanels::default()
                },
                ..WorkspaceLayout::DEFAULT
            },
            1_406.0,
            700.0,
        );
        assert_eq!(folded.mixer.open_height(), None);
        assert!((arranged.mixer_max - 350.0).abs() < 0.01);
    }
}
