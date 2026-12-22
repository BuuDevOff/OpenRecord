//! The Production workspace (ADR-0041, `TASK.md` 11.5): resizable splits,
//! folded panels, the mixer's dock, preview only and saved layouts, and
//! how they are kept between sessions.
//!
//! [`Workspace`] holds the layout the user asked for; [`model`] fits it
//! to the room the window gives each time the tab is drawn, so a narrow
//! window never changes what is saved. Every change is saved once the
//! layout stays unchanged for [`SAVE_DELAY`], on the background executor:
//! a drag writes the file once, after the pointer stops. A save that
//! fails is said in a notification, once until a save succeeds.

mod buttons;
mod menu;
pub(super) mod model;
#[cfg(test)]
mod restart_tests;
mod stage_host;
mod state;
#[cfg(test)]
mod window_tests;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{prelude::*, App, Context, Entity, FocusHandle, Task, Window};
use openrecord_application::ports::panel_windows::PanelKind;
use openrecord_application::ports::workspace::{
    Motion, WorkspaceLayout, WorkspaceState, MIXER_MIN, RAIL_MAX, RAIL_MIN,
};

pub(super) use self::buttons::LayoutBar;
use self::menu::LayoutRename;
pub(super) use self::menu::{LayoutMenu, MenuCommand};
use self::model::Arrangement;
pub(super) use self::stage_host::StageHost;
use super::ProductionView;
use crate::components::{
    splitter_drag_value, Grows, OnChange, SplitterAxis, SplitterInput, SplitterValue,
};
use crate::locale::{self, fill, say, Key};
use crate::native::notifications::{self, Notification, NotificationTone};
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
            Self::Left => say(Key::PanelResizeLeft),
            Self::Right => say(Key::PanelResizeRight),
            Self::Mixer => say(Key::PanelResizeMixer),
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
    /// The name field open in the layout menu, in place of a saved layout.
    rename: Option<LayoutRename>,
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
    /// The last save failed, and the user was told.
    save_failed: bool,
}

impl Workspace {
    /// The workspace of a new Production view: the saved state, read from
    /// memory (the store read its file when it was opened).
    pub(super) fn new(stage_host: Entity<StageHost>, cx: &mut Context<'_, ProductionView>) -> Self {
        let production = cx.weak_entity();
        let bar = cx.new(|cx| LayoutBar::new(production, cx));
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
            rename: None,
            bar,
            stage_host,
            edits: 0,
            saved_edits: 0,
            save_task: None,
            save_failed: false,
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
        state::resize(&mut self.state.layout, handle, size)
    }

    /// Change the layout with `change`. Returns whether it changed.
    pub(super) fn change(&mut self, change: impl FnOnce(&mut WorkspaceLayout)) -> bool {
        let before = self.state.layout;
        change(&mut self.state.layout);
        self.state.layout != before
    }

    /// Save the current layout under the first free name "Layout N"; with
    /// eight saved already, the oldest one makes room.
    pub(super) fn save_current(&mut self) {
        state::save_current(&mut self.state);
    }

    /// Show the saved layout at `index`. Returns whether the layout
    /// changed.
    pub(super) fn apply(&mut self, index: usize) -> bool {
        state::apply_saved(&mut self.state, index)
    }

    /// Close the layout menu and its name field, at once.
    fn drop_menu(&mut self) {
        self.menu = None;
        self.rename = None;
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

/// Tell GPUI whether to reduce motion. Its animations and springs then
/// draw their end state at once, and the pointer light stays off.
fn apply_motion(motion: Motion, cx: &mut App) {
    cx.set_reduce_motion(motion == Motion::Reduced);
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
        if !self.show_panel_window(PanelKind::Scenes, cx) {
            self.change_layout(state::toggle_left_rail, cx);
        }
    }

    /// Fold or unfold the right rail.
    pub(super) fn toggle_right_rail(&mut self, cx: &mut Context<'_, Self>) {
        if self
            .panels
            .takes_right_rail(self.workspace.layout(), self.right_rail_used())
        {
            self.show_panel_window(PanelKind::Channels, cx);
        } else {
            self.change_layout(state::toggle_right_rail, cx);
        }
    }

    /// Fold the mixer to its header, or open it.
    pub(super) fn toggle_mixer(&mut self, cx: &mut Context<'_, Self>) {
        if !self.show_panel_window(PanelKind::Mixer, cx) {
            self.change_layout(state::toggle_mixer, cx);
        }
    }

    /// Move the mixer to the other dock.
    pub(super) fn toggle_mixer_dock(&mut self, cx: &mut Context<'_, Self>) {
        self.change_layout(state::toggle_mixer_dock, cx);
    }

    /// Show the preview alone, or the whole workspace again.
    pub(super) fn toggle_preview_only(&mut self, cx: &mut Context<'_, Self>) {
        self.workspace.drop_menu();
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
        self.dismiss_layout_menu(window, cx);
        match command {
            MenuCommand::Reset => {
                self.dock_every_panel(cx);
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
        self.workspace.drop_menu();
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
    /// as the view goes away. A failure has nowhere left to be shown but
    /// the log.
    pub(super) fn save_workspace_now(&mut self, cx: &App) {
        let workspace = &mut self.workspace;
        if workspace.saved_edits == workspace.edits {
            return;
        }
        workspace.save_task = None;
        if let Some(services) = cx.try_global::<UiServices>() {
            if let Err(error) = services.workspace.save(&workspace.state) {
                tracing::warn!(%error, "the workspace layout was not saved");
            }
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
            let _ = this.update(cx, |view, cx| match saved {
                Ok(()) => {
                    let workspace = &mut view.workspace;
                    workspace.saved_edits = workspace.saved_edits.max(edit);
                    workspace.save_failed = false;
                }
                Err(error) => {
                    tracing::warn!(%error, "the workspace layout was not saved");
                    view.say_workspace_not_saved(error.to_string(), cx);
                }
            });
        }));
    }

    /// Tell the user that the layout was not saved, for `reason`: once,
    /// until a save succeeds, for every change tries again.
    fn say_workspace_not_saved(&mut self, reason: String, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.workspace.save_failed, true) {
            return;
        }
        let said = fill(
            Key::WorkspaceNotSaved,
            locale::language(cx),
            &[("reason", &reason)],
        );
        notifications::post(
            Notification::new(NotificationTone::Failure, said).with_details(reason),
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::workspace::CollapsedPanels;

    use super::model::{arrange, MixerPlace, MixerShown};
    use super::*;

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
