# ADR-0209: Accessible names, and the screen reader walk

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3 (screen-reader support where the backend
  permits), 11.3b (icons, tooltips, focus), 11.10 (keyboard-only
  workflows); ADR-0040 (headless UI tests), ADR-0041 (the workspace and
  its cached views), ADR-0118 (the catalog).
- **Code:** `crates/ui/src/views/a11y_audit.rs` (the test-only reader of
  GPUI's accessibility tree and the Tab walk),
  `crates/ui/src/views/accessibility_tests.rs`,
  `crates/ui/src/views/screen_reader.rs` (`cached`),
  `crates/ui/src/components/{button,ghost_button,toggle,slider,segmented,tab_bar}.rs`,
  the walks in `views/production/scenes/accessible_names_tests.rs` and
  `views/recovery/tests.rs`.
- **Supersedes / superseded by:** none

## Context

GPUI 0.3.0 exposes an element to screen readers (AccessKit: UI
Automation on Windows, NSAccessibility on macOS, AT-SPI on Linux) only
when the element has both an id and a role; its name is whatever the
element sets with `aria_label`. Text drawn inside an element is not a
node of the tree, so a button whose only name is the text it shows is
read as "button" and nothing else. A focusable element with no role has
no node at all: when it takes the focus, the screen reader is told of no
focused element and reads the window's title instead.

An audit of the interface with a screen reader attached (GPUI's test
window, `simulate_accessibility_activation`, `debug_a11y_tree_json`)
found, before this change:

- the tabs of the title bar, every option of every segmented control and
  every slider without a name, the sliders without a role or value;
- every segmented control (a radio group) without a name;
- every control of the scenes rail, the stage and the layout buttons
  missing from the tree on most frames. These views are embedded with
  `Entity::cached` (ADR-0041). GPUI builds the accessibility tree while it
  prepaints, and a cached view whose prepaint is reused adds no nodes:
  the view drops out of the tree on every frame it does not change. The
  mixer's strips are cached the same way.

## Decision

1. **The shared components carry their role and state.** `button` and
   `icon_only_button` are buttons, and `button` takes its label as its
   name; `ghost_button` is a button; `toggle` is a switch that says
   whether it is on. The slider is a slider from 0 to 100 by 1 with its
   value as a number and as its readout ("72 %"), and answers the
   increment and decrement actions. A caller's own `role` or
   `aria_label` still wins.
2. **Composite widgets read out their cursor.** Each tab of the tab bar
   and each option of a segmented control is named by its label, with
   its place in the row; the tab under the cursor, or the option chosen,
   claims to be the focused node (`aria_active_descendant`) while the bar
   or the control has the focus, so each arrow key reads the new tab or
   choice out. The caller names the list or the group: the tab bar is
   "Sections", a segmented control takes the title of its setting.
3. **No cached view while a screen reader listens.**
   `views::screen_reader::cached(view, style, read)` embeds a view with
   `Entity::cached` while no screen reader is attached, and draws it
   afresh every frame, in a box laid out from the same style, while one
   is (`Window::is_a11y_active`). The scenes rail, the stage, the layout
   buttons and the mixer strips use it. A headless test checks that the
   layout is the same either way.
4. **A test walks what a screen reader user walks.** `a11y_audit`
   reads the dump of the last frame's tree and walks a window's Tab stops
   from the focus around to it again. A stop fails when it is not a node,
   or when its node lacks a control's role (button, switch, check box,
   radio button or group, tab or tab list, slider, splitter, list, list
   item, tree item, grid cell, menu item, text input, combo box, dialog),
   a name, or the value its role announces (a slider's number, a switch's
   state). Every node of the tree with a control's role, or that answers
   a click or a focus, is held to the same rule. The walks cover the
   Production tab (empty, and with scenes, channels and mixer strips),
   every Settings page, the recovery notice, report and question, and the
   recordings library.

## Consequences

- With a screen reader attached, the scenes rail, the stage, the layout
  buttons and the mixer strips render every frame, and Production
  redraws with every preview frame: more CPU while a screen reader
  listens, none without one. The cost is not measured.
- When GPUI keeps the accessibility nodes of a reused prepaint, `cached`
  can go back to caching always; the walk test will show whether it
  does.
- A new control that forgets its name fails the walk of the view that
  shows it, as long as a walk opens that state. States no walk opens yet:
  the destination form and the platform picker, the hotkey editor, the
  menus, dialogs, the Audio page with a saved routing and its matrix,
  the inspector, studio mode, the Marketplace tab.
- Names drawn from settings titles that are not on the catalog yet
  (Appearance, the destination form) are English until those pages move
  to it. "Sections", the tab bar's name, is English as the tabs are.
- Nothing here was checked with a real screen reader (Narrator, NVDA,
  VoiceOver, Orca); the tree is what GPUI hands AccessKit, and AccessKit's
  mapping to each platform is its own.
