//! Single-line text field, for the Settings forms (TASK.md 11.7).
//!
//! GPUI 0.3 has no text field, so [`TextInput`] is a GPUI entity with a
//! custom element that shapes one line of text and paints its caret,
//! selection and input-method composition, after
//! `gpui-0.3.0/examples/input.rs`. Typed text and input-method
//! composition arrive through the platform text services
//! ([`EntityInputHandler`]); editing keys through key-down events mapped
//! by [`keys::command_for`]. The editing rules live in the pure
//! [`buffer`] module.
//!
//! A secret field (stream keys, tokens) shows one bullet per character
//! until the user presses Show, hides again whenever focus leaves the
//! field, never copies or cuts to the clipboard, and gives text services
//! bullets instead of its text. Its value is read only by borrowing
//! ([`TextInput::with_secret`]) or by moving it out
//! ([`TextInput::take_secret`]); [`TextInput::wipe`] zeroes it.
//!
//! The look follows `docs/design/visual-direction.md`: a sunken glass well
//! as high as a button, a steady violet caret (no blinking, so nothing
//! redraws between interactions), the violet glow of the other controls
//! while it has focus, and the shared focus ring ([`focus_ring`]) when the
//! keyboard moved focus to the field or to its Show button. The ring is
//! laid over the field, so the field keeps its size and an invalid
//! field keeps its error border while focused.

mod buffer;
mod graphemes;
mod keys;
#[cfg(test)]
mod tests;

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use gpui::{
    div, fill, point, prelude::*, relative, size, App, Bounds, BoxShadow, ClickEvent,
    ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, FontWeight, GlobalElementId, Hsla,
    InspectorElementId, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, Role, ShapedLine, SharedString, Style, Subscription,
    TextAlign, TextInputAction, TextInputConfiguration, TextRun, UTF16Selection, UnderlineStyle,
    Window, WindowId,
};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::services::input_share::InputShare;

use self::buffer::{scroll_to_reveal, EditBuffer};
use self::keys::{command_for, EditCommand, Os};
use super::focus_ring::focus_ring;
use crate::locale::{self, say, text, Key, Locale};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, px, radius, spacing};

/// Field height: the height of a button, so rows of fields and buttons
/// line up.
pub const FIELD_HEIGHT: f32 = 34.0;
/// Width of the caret.
const CARET_WIDTH: f32 = 2.0;
/// Room kept between the caret and the edges of a scrolled field.
const SCROLL_MARGIN: f32 = 8.0;
/// Height of the Show and Hide button inside a secret field.
const REVEAL_HEIGHT: f32 = 24.0;
/// Opacity of a disabled field, as for disabled buttons.
const DISABLED_OPACITY: f32 = 0.45;
/// Alpha of the selection highlight over the accent.
const SELECTION_ALPHA: f32 = 0.35;

/// What a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    /// Text shown as typed.
    Plain,
    /// A secret, shown as bullets unless `revealed`.
    Secret {
        /// Whether the user pressed Show.
        revealed: bool,
    },
}

/// How a field looks and whether it takes input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldState {
    /// Editable.
    #[default]
    Normal,
    /// Editable, with a red border: its value failed validation.
    Invalid,
    /// Dimmed, not focusable, and ignores input.
    Disabled,
}

/// What a field tells the view that owns it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputEvent {
    /// The user changed the text.
    Changed,
    /// The user pressed Enter.
    Submitted,
    /// The user pressed Escape.
    Cancelled,
}

/// A field that has the focus, for [`InputShare::typing`], until dropped.
struct Typing {
    share: Arc<InputShare>,
    field: u64,
}

impl Typing {
    fn new(cx: &Context<'_, TextInput>) -> Option<Self> {
        let share = Arc::clone(&cx.try_global::<UiServices>()?.inputs);
        let field = cx.entity_id().as_u64();
        share.typing(field, true);
        Some(Self { share, field })
    }
}

impl Drop for Typing {
    fn drop(&mut self) {
        self.share.typing(self.field, false);
    }
}

/// A single-line text field. Create it with [`TextInput::plain`] or
/// [`TextInput::secret`] inside `cx.new`, and subscribe to its
/// [`TextInputEvent`]s.
pub struct TextInput {
    focus: FocusHandle,
    /// Focus of the Show and Hide button of a secret field, a separate
    /// tab stop inside the field.
    reveal_focus: FocusHandle,
    buffer: EditBuffer,
    placeholder: SharedString,
    aria_label: SharedString,
    kind: InputKind,
    state: FieldState,
    /// The line painted last, for hit testing and the platform.
    last_layout: Option<ShapedLine>,
    /// Where that line was painted, before scrolling.
    last_bounds: Option<Bounds<Pixels>>,
    /// How far the text is scrolled left to keep the caret in view.
    scroll_x: Pixels,
    /// Whether a mouse drag is extending the selection.
    selecting: bool,
    /// Hides a revealed secret when focus leaves the field. Created on
    /// first render, which is the first time a window is at hand.
    focus_out: Option<(WindowId, Subscription)>,
    /// Holds the inputs back from the plugins while the field has the focus.
    typing: Option<Typing>,
    /// Whether what is around the field draws its frame (see [`Self::bare`]).
    bare: bool,
}

impl TextInput {
    /// An empty plain field accepting up to `max_len` bytes of UTF-8.
    /// `aria_label` names it for screen readers; use the visible label.
    ///
    /// Input past `max_len` is cut at a grapheme cluster boundary without
    /// a word. A form that validates a length should give its field more
    /// room than that length, so an over-long paste is reported rather
    /// than cut down to a value that passes.
    pub fn plain(
        placeholder: impl Into<SharedString>,
        aria_label: impl Into<SharedString>,
        max_len: usize,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        Self::new(
            EditBuffer::plain(max_len),
            InputKind::Plain,
            placeholder.into(),
            aria_label.into(),
            cx,
        )
    }

    /// An empty plain field that says `placeholder` and is named
    /// `aria_label`, both in the language of the moment: it takes the new
    /// words as soon as the language changes.
    pub(crate) fn named(
        placeholder: Key,
        aria_label: Key,
        max_len: usize,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        Self::following(
            move || [say(placeholder).into(), say(aria_label).into()],
            max_len,
            cx,
        )
    }

    /// An empty visible field whose placeholder and name for screen readers
    /// are what `words` gives, asked again when the language changes: for a
    /// name with a slot, or a placeholder no language translates.
    pub(crate) fn following(
        words: impl Fn() -> [SharedString; 2] + 'static,
        max_len: usize,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let [placeholder, aria_label] = words();
        cx.observe_global::<Locale>(move |input, cx| {
            let [placeholder, aria_label] = words();
            input.set_labels(placeholder, aria_label, cx);
        })
        .detach();
        Self::plain(placeholder, aria_label, max_len, cx)
    }

    /// An empty secret field, hidden, accepting up to `max_len` bytes,
    /// all reserved up front (see [`TextInput::plain`] on choosing it).
    pub fn secret(
        placeholder: impl Into<SharedString>,
        aria_label: impl Into<SharedString>,
        max_len: usize,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        Self::new(
            EditBuffer::secret(max_len),
            InputKind::Secret { revealed: false },
            placeholder.into(),
            aria_label.into(),
            cx,
        )
    }

    fn new(
        buffer: EditBuffer,
        kind: InputKind,
        placeholder: SharedString,
        aria_label: SharedString,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            reveal_focus: cx.focus_handle().tab_stop(true),
            buffer,
            placeholder,
            aria_label,
            kind,
            state: FieldState::Normal,
            last_layout: None,
            last_bounds: None,
            scroll_x: px(0.0),
            selecting: false,
            focus_out: None,
            typing: None,
            bare: false,
        }
    }

    /// This field without its frame, its glow and its ring: part of a card
    /// that draws them around everything it holds.
    #[must_use]
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Put `text` at the caret, over the selection, as if it was typed:
    /// a button's way to write in the field.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.is_enabled() {
            self.buffer.paste(text);
            self.text_changed(window, cx);
        }
    }

    /// Put `word` at the caret, set apart from what is before it and ready
    /// for what comes after by one space.
    pub fn insert_word(&mut self, word: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        let start = self.buffer.selected_range().start;
        let before = self.buffer.plain_text().get(..start).unwrap_or_default();
        let joined = before
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace());
        let space = if joined { " " } else { "" };
        self.insert(&format!("{space}{word} "), window, cx);
    }

    /// The text of a plain field. Empty for a secret field: borrow a
    /// secret with [`TextInput::with_secret`] instead.
    pub fn text(&self) -> &str {
        self.buffer.plain_text()
    }

    /// Run `read` on the value without copying it: how validation reads a
    /// secret.
    pub fn with_secret<R>(&self, read: impl FnOnce(&str) -> R) -> R {
        self.buffer.with_text(read)
    }

    /// Move the value out as a [`Secret`], leaving the field empty and
    /// hidden. The field keeps no copy.
    pub fn take_secret(&mut self, cx: &mut Context<'_, Self>) -> Secret {
        let secret = Secret::new(self.buffer.take());
        self.forget_display();
        cx.notify();
        secret
    }

    /// Empty the field and overwrite the memory that held its value. Call
    /// it before dropping a secret field.
    pub fn wipe(&mut self, cx: &mut Context<'_, Self>) {
        self.buffer.wipe();
        self.forget_display();
        cx.notify();
    }

    /// This field holding `text`, caret at the end: for a field that opens
    /// on a stored value. Not for secrets, which are never loaded back
    /// into a field.
    #[must_use]
    pub fn with_text(mut self, text: &str) -> Self {
        debug_assert!(!self.buffer.is_secret(), "secrets are not loaded back");
        self.buffer.set_text(text);
        self
    }

    /// Replace the text of a plain field, caret at the end, without
    /// telling the owner: for a field that shows a value changed
    /// elsewhere, such as a number snapped or set by a drag. Not for
    /// secrets.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<'_, Self>) {
        debug_assert!(!self.buffer.is_secret(), "secrets are not loaded back");
        if self.buffer.plain_text() != text {
            self.buffer.set_text(text);
            self.forget_display();
            cx.notify();
        }
    }

    /// This field with its whole text selected, so typing replaces it: for
    /// a rename, where the old name is usually typed over.
    #[must_use]
    pub fn with_all_selected(mut self) -> Self {
        self.buffer.select_all();
        self
    }

    /// Change the placeholder and the accessible name, when what the
    /// field asks for changes (a stream key becoming a bearer token).
    pub fn set_labels(
        &mut self,
        placeholder: impl Into<SharedString>,
        aria_label: impl Into<SharedString>,
        cx: &mut Context<'_, Self>,
    ) {
        self.placeholder = placeholder.into();
        self.aria_label = aria_label.into();
        cx.notify();
    }

    /// The placeholder and the name for screen readers.
    #[cfg(test)]
    pub(crate) fn labels(&self) -> [&str; 2] {
        [&self.placeholder, &self.aria_label]
    }

    /// Mark the field valid, invalid or disabled.
    pub fn set_state(&mut self, state: FieldState, cx: &mut Context<'_, Self>) {
        if self.state != state {
            self.state = state;
            cx.notify();
        }
    }

    /// Whether a secret field currently shows its value.
    pub fn is_revealed(&self) -> bool {
        matches!(self.kind, InputKind::Secret { revealed: true })
    }

    /// Show or hide the value of a secret field. No effect on a plain
    /// field.
    ///
    /// Hiding also drops the line painted last, which holds the value as
    /// it was shown: a field that is no longer drawn (its tab hidden)
    /// would otherwise keep it until it is painted again. Hit testing and
    /// the platform get nothing until then.
    pub fn set_revealed(&mut self, revealed: bool, cx: &mut Context<'_, Self>) {
        if let InputKind::Secret { revealed: current } = &mut self.kind {
            if *current != revealed {
                *current = revealed;
                if !revealed {
                    self.last_layout = None;
                }
                cx.notify();
            }
        }
    }

    /// Drop everything derived from the value that was painted, and hide
    /// a secret again.
    fn forget_display(&mut self) {
        self.last_layout = None;
        self.scroll_x = px(0.0);
        self.selecting = false;
        if let InputKind::Secret { revealed } = &mut self.kind {
            *revealed = false;
        }
    }

    fn is_enabled(&self) -> bool {
        self.state != FieldState::Disabled
    }

    fn text_changed(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn selection_changed(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    // ----- Keyboard -----

    fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Keys pressed on the Show button bubble through the field.
        if !self.is_enabled() || !self.focus.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        let Some(command) = command_for(&keystroke.key, keystroke.modifiers, Os::current()) else {
            return;
        };
        cx.stop_propagation();
        self.apply(command, window, cx);
    }

    fn apply(&mut self, command: EditCommand, window: &mut Window, cx: &mut Context<'_, Self>) {
        match command {
            EditCommand::Move(motion) => {
                self.buffer.move_caret(motion);
                self.selection_changed(window, cx);
            }
            EditCommand::Select(motion) => {
                self.buffer.select(motion);
                self.selection_changed(window, cx);
            }
            EditCommand::SelectAll => {
                self.buffer.select_all();
                self.selection_changed(window, cx);
            }
            EditCommand::Delete(motion) => {
                if self.buffer.delete(motion) {
                    self.text_changed(window, cx);
                }
            }
            EditCommand::Copy => {
                // `selected_text` is `None` for a secret.
                if let Some(text) = self.buffer.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                }
            }
            EditCommand::Cut => {
                if let Some(text) = self.buffer.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                    self.buffer.delete_selection();
                    self.text_changed(window, cx);
                }
            }
            EditCommand::Paste => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, window, cx);
                }
            }
            EditCommand::Submit => cx.emit(TextInputEvent::Submitted),
            EditCommand::Cancel => cx.emit(TextInputEvent::Cancelled),
        }
    }

    // ----- Mouse -----

    /// Content offset under `position`, from the line painted last.
    fn offset_at(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.last_bounds, self.last_layout.as_ref()) else {
            return 0;
        };
        let display = self.buffer.display(self.is_revealed());
        if display.text().is_empty() {
            return 0;
        }
        let index = if position.y < bounds.top() {
            0
        } else if position.y > bounds.bottom() {
            display.text().len()
        } else {
            line.closest_index_for_x(position.x - bounds.left() + self.scroll_x)
        };
        display.to_content(index)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.is_enabled() {
            return;
        }
        window.request_virtual_keyboard();
        let offset = self.offset_at(event.position);
        match event.click_count {
            0 | 1 if event.modifiers.shift => self.buffer.select_to(offset),
            0 | 1 => self.buffer.move_to(offset),
            2 => self.buffer.select_segment_at(offset),
            _ => self.buffer.select_all(),
        }
        self.selecting = event.click_count <= 1;
        self.selection_changed(window, cx);
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.selecting && event.pressed_button == Some(MouseButton::Left) {
            let offset = self.offset_at(event.position);
            self.buffer.select_to(offset);
            self.selection_changed(window, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<'_, Self>) {
        self.selecting = false;
    }

    // ----- Secret -----

    fn on_reveal_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let revealed = !self.is_revealed();
        self.set_revealed(revealed, cx);
        // Back to the text, so typing goes on; focus stays inside the
        // field, so the value is not hidden again.
        window.focus(&self.focus, cx);
    }

    /// GPUI reports focus leaving when focus moves elsewhere, when the
    /// window stops being active, and when the field is no longer drawn
    /// (the focus path of the new frame lacks it; `Window::draw` in
    /// gpui-0.3.0 `src/window.rs`).
    fn on_focus_out(&mut self, cx: &mut Context<'_, Self>) {
        self.selecting = false;
        self.typing = None;
        self.set_revealed(false, cx);
    }

    /// While the field has the focus of the window in front, no plugin is
    /// told of a key (ADR-0461). Drawn as the focus comes, so before a key.
    fn hold_inputs_back(&mut self, window: &Window, cx: &Context<'_, Self>) {
        let has_focus = self.focus.is_focused(window) && window.is_window_active();
        if has_focus != self.typing.is_some() {
            self.typing = has_focus.then(|| Typing::new(cx)).flatten();
        }
    }

    fn reveal_button(
        &self,
        palette: &Palette,
        keyboard: bool,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let (label, named) = if self.is_revealed() {
            (Key::TextInputHide, Key::TextInputHideNamed)
        } else {
            (Key::TextInputShow, Key::TextInputShowNamed)
        };
        let label = text(label, language);
        let name = locale::fill(
            named,
            language,
            &[("name", &lowercase_first(&self.aria_label))],
        );
        let hover = palette.raised_hover;
        // A transparent border: the button keeps the size it had when focus
        // coloured its border, so nothing in the field moves.
        let transparent = Hsla {
            a: 0.0,
            ..palette.focus_ring
        };
        let button = div()
            .id(ElementId::NamedInteger(
                "text-input-reveal".into(),
                cx.entity_id().as_u64(),
            ))
            .role(Role::Button)
            .aria_label(name)
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .h(px(REVEAL_HEIGHT))
            .px(px(spacing::S))
            .rounded(px(radius::SM))
            .border_1()
            .border_color(transparent)
            .text_size(px(font_size::CAPTION))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.accent_text)
            .child(label);
        if !self.is_enabled() {
            return button;
        }
        let button = button
            .track_focus(&self.reveal_focus)
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            // Keep the press from moving the caret of the field around it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(Self::on_reveal_click));
        if keyboard && self.reveal_focus.is_focused(window) {
            let ring = focus_ring(radius::SM, 1.0, palette);
            #[cfg(test)]
            let ring = ring.debug_selector(|| "text-input-reveal-ring".to_owned());
            button.child(ring)
        } else {
            button
        }
    }
}

/// `label` with its first letter in lower case, to follow a verb.
fn lowercase_first(label: &str) -> String {
    let mut chars = label.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl fmt::Debug for TextInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextInput")
            .field("aria_label", &self.aria_label)
            .field("kind", &self.kind)
            .field("state", &self.state)
            .field("buffer", &self.buffer)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<String> {
        // Text services read bullets from a secret, never the secret.
        let (text, actual) = if self.buffer.is_secret() {
            self.buffer.bullets_for_utf16(&range_utf16)
        } else {
            self.buffer.text_for_utf16(&range_utf16)
        };
        adjusted_range.replace(actual);
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.buffer.range_to_utf16(&self.buffer.selected_range()),
            reversed: self.buffer.is_reversed(),
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<Range<usize>> {
        self.buffer
            .marked_range()
            .map(|range| self.buffer.range_to_utf16(&range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.buffer.unmark();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.is_enabled() {
            return;
        }
        if let Some(mut text) = item.text() {
            self.buffer.paste(&text);
            if self.buffer.is_secret() {
                buffer::scrub(&mut text);
            }
            self.text_changed(window, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.is_enabled() {
            return;
        }
        self.buffer.replace_utf16(range_utf16.as_ref(), text);
        self.text_changed(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.is_enabled() {
            return;
        }
        self.buffer.replace_and_mark_utf16(
            range_utf16.as_ref(),
            new_text,
            new_selected_range.as_ref(),
        );
        self.text_changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.last_layout.as_ref()?;
        // Compare with what is drawn: bullets for a hidden secret.
        let display = self.buffer.display(self.is_revealed());
        if line.text.as_str() != display.text() {
            return None;
        }
        let range = display.range_to_display(&self.buffer.range_from_utf16(&range_utf16));
        let left = element_bounds.left() - self.scroll_x;
        Some(Bounds::from_corners(
            point(left + line.x_for_index(range.start), element_bounds.top()),
            point(left + line.x_for_index(range.end), element_bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, element_bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<usize> {
        let local = self.last_bounds?.localize(&point)?;
        let line = self.last_layout.as_ref()?;
        let display = self.buffer.display(self.is_revealed());
        if line.text.as_str() != display.text() {
            return None;
        }
        let index = line.closest_index_for_x(local.x + self.scroll_x);
        Some(self.buffer.offset_to_utf16(display.to_content(index)))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.buffer.set_selected_utf16(&range_utf16);
        self.selection_changed(window, cx);
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<usize> {
        Some(self.buffer.len_utf16())
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> bool {
        self.is_enabled()
    }

    fn text_input_configuration(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> TextInputConfiguration {
        // No autocorrect, suggestions or capitals: these are names,
        // addresses and keys, not prose.
        TextInputConfiguration {
            input_action: TextInputAction::Done,
            ..TextInputConfiguration::default()
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // Followed in the window that draws the field now: a panel's field
        // moves with it to a window of its own and back (ADR-0315).
        let drawn_in = window.window_handle().window_id();
        if self
            .focus_out
            .as_ref()
            .is_none_or(|(window, _)| *window != drawn_in)
        {
            let left = cx.on_focus_out(&self.focus, window, |this, _event, _window, cx| {
                this.on_focus_out(cx);
            });
            self.focus_out = Some((drawn_in, left));
        }
        self.hold_inputs_back(window, cx);
        let palette = cx.global::<Appearance>().settings.palette();
        let shared = palette.shared;
        let element = TextElement {
            input: cx.entity(),
            text: palette.text,
            placeholder: palette.text_faint,
            caret: shared.accent_hover,
            selection: Hsla {
                a: SELECTION_ALPHA,
                ..shared.accent
            },
        };
        let border = if self.state == FieldState::Invalid {
            palette.error_text
        } else {
            palette.border
        };
        let shade = BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
            .blur_radius(px(2.0))
            .inset();
        let keyboard = window.last_input_was_keyboard();
        let field = div()
            .id(ElementId::NamedInteger(
                "text-input".into(),
                cx.entity_id().as_u64(),
            ))
            .role(if self.buffer.is_secret() {
                Role::PasswordInput
            } else {
                Role::TextInput
            })
            .aria_label(self.aria_label.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(spacing::XS))
            .w_full()
            .h(px(FIELD_HEIGHT))
            .when(!self.bare, |field| {
                field
                    .px(px(spacing::M))
                    .rounded(px(radius::MD))
                    .border_1()
                    .border_color(border)
                    .bg(palette.well)
                    .shadow(vec![shade.clone()])
            })
            .text_size(px(font_size::BODY))
            .text_color(palette.text)
            .child(div().flex_1().min_w_0().overflow_hidden().child(element));
        #[cfg(test)]
        let field = field.debug_selector(|| "text-input-field".to_owned());
        let field = if matches!(self.kind, InputKind::Secret { .. }) {
            field.child(self.reveal_button(&palette, keyboard, window, cx))
        } else {
            field
        };
        if !self.is_enabled() {
            return field.opacity(DISABLED_OPACITY);
        }
        let glow = BoxShadow::new(px(0.0), px(0.0), shared.glow).blur_radius(shared.glow_radius);
        let field = field
            .track_focus(&self.focus)
            .key_context("TextInput")
            .cursor(CursorStyle::IBeam)
            // Any focus lights the glow; the border keeps its colour, so an
            // invalid field stays red while it is edited.
            .when(!self.bare, |field| {
                field.focus(move |style| style.shadow(vec![shade, glow]))
            })
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move));
        // The ring follows the keyboard, as in every other control: a
        // click into the field shows the caret and the glow, no ring.
        if keyboard && !self.bare && self.focus.is_focused(window) {
            let ring = focus_ring(radius::MD, 1.0, &palette);
            #[cfg(test)]
            let ring = ring.debug_selector(|| "text-input-ring".to_owned());
            field.child(ring)
        } else {
            field
        }
    }
}

/// The line of text inside a field: shaped, scrolled and painted with its
/// selection, caret and composition underline.
struct TextElement {
    input: Entity<TextInput>,
    text: Hsla,
    placeholder: Hsla,
    caret: Hsla,
    selection: Hsla,
}

/// What [`TextElement::prepaint`] works out for [`TextElement::paint`].
struct PrepaintState {
    line: Option<ShapedLine>,
    caret: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    scroll_x: Pixels,
}

impl TextElement {
    /// One text run over `len` bytes, with the composition `marked` (in
    /// display bytes) underlined.
    fn runs(base: TextRun, len: usize, marked: Option<Range<usize>>) -> Vec<TextRun> {
        let Some(marked) = marked.filter(|marked| !marked.is_empty()) else {
            return vec![TextRun { len, ..base }];
        };
        let underlined = TextRun {
            len: marked.len(),
            underline: Some(UnderlineStyle {
                color: Some(base.color),
                thickness: px(1.0),
                wavy: false,
            }),
            ..base.clone()
        };
        [
            TextRun {
                len: marked.start,
                ..base.clone()
            },
            underlined,
            TextRun {
                len: len.saturating_sub(marked.end),
                ..base
            },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect()
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let buffer = &input.buffer;
        // The only text ever shaped: bullets for a hidden secret.
        let display = buffer.display(input.is_revealed());
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let (text, color, marked) = if display.text().is_empty() {
            (input.placeholder.clone(), self.placeholder, None)
        } else {
            let marked = buffer
                .marked_range()
                .map(|marked| display.range_to_display(&marked));
            (SharedString::new(display.text()), self.text, marked)
        };
        let base = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = Self::runs(base, text.len(), marked);
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        let selected = display.range_to_display(&buffer.selected_range());
        let caret_x = line.x_for_index(display.to_display(buffer.cursor()));
        let scroll_x = px(scroll_to_reveal(
            f32::from(input.scroll_x),
            f32::from(caret_x),
            f32::from(line.width()) + CARET_WIDTH,
            f32::from(bounds.size.width),
            SCROLL_MARGIN,
        ));
        let left = bounds.left() - scroll_x;
        let (selection, caret) = if selected.is_empty() {
            let caret = Bounds::new(
                point(left + caret_x, bounds.top()),
                size(px(CARET_WIDTH), bounds.size.height),
            );
            (None, Some(fill(caret, self.caret)))
        } else {
            let selection = Bounds::from_corners(
                point(left + line.x_for_index(selected.start), bounds.top()),
                point(left + line.x_for_index(selected.end), bounds.bottom()),
            );
            (Some(fill(selection, self.selection)), None)
        };
        PrepaintState {
            line: Some(line),
            caret,
            selection,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let input = self.input.read(cx);
        let focus = input.focus.clone();
        let enabled = input.is_enabled();
        if enabled {
            window.handle_input(
                &focus,
                ElementInputHandler::new(bounds, self.input.clone()),
                cx,
            );
        }
        let Some(line) = prepaint.line.take() else {
            return;
        };
        let focused = enabled && focus.is_focused(window);
        let origin = point(bounds.left() - prepaint.scroll_x, bounds.top());
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if focused {
                if let Some(selection) = prepaint.selection.take() {
                    window.paint_quad(selection);
                }
            }
            // Painting fails only if a glyph cannot be rasterized; the
            // field then shows what it could draw.
            let _ = line.paint(
                origin,
                window.line_height(),
                TextAlign::Left,
                None,
                window,
                cx,
            );
            if focused {
                if let Some(caret) = prepaint.caret.take() {
                    window.paint_quad(caret);
                }
            }
        });
        let scroll_x = prepaint.scroll_x;
        self.input.update(cx, |input, _| {
            input.last_layout = Some(line);
            input.last_bounds = Some(bounds);
            input.scroll_x = scroll_x;
        });
    }
}
