//! Drawing the patchbay: group frames, links, boxes, the gesture in
//! progress and the minimap, in one canvas. Only what the scene's culling
//! keeps in view is drawn. While a way is lit ([`super::lit`]), what is
//! not on it is drawn faint; the grid shows only while boxes are moved
//! on it. The wires into the recording and the channels
//! ([`super::sinks`]) are drawn as links are, dashed where a channel only
//! carries the stream mix because nothing else was chosen for it.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui::{
    fill, point as px_point, px, quad, size, App, BorderStyle, Bounds, ContentMask, Hsla,
    PathBuilder, Pixels, ShapedLine, SharedString, TextAlign, TextRun, TruncateFrom, Window,
};
use openrecord_domain::audio_routing::node_editor::scene::{NODE_HEIGHT, PORT_RADIUS};
use openrecord_domain::audio_routing::node_editor::{
    link_activity, Activity, Camera, Item, LinkCurve, Minimap, NodeCategory, Rect, Scene,
    SceneNode, Selection, Sink, Size,
};
use openrecord_domain::audio_routing::{BusKind, NodeRef, Point, Rgb, TapPoint, Viewport};
use openrecord_domain::ids::DestinationId;

use super::linking::Verdict;
use super::lit::LitPath;
use super::sinks::End;
use super::PaintStats;
use crate::components::menu_fill;
use crate::locale::{self, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, radius, spacing};

/// Canvas units between two grid lines drawn.
const GRID_LINES: f32 = 64.0;
/// Grid lines closer than this on screen are not drawn.
const MIN_GRID_PIXELS: f32 = 12.0;
/// Below this zoom, titles are not drawn.
const MIN_TITLE_ZOOM: f32 = 0.3;
/// From this zoom on, a box says what it is under its title.
const MIN_KIND_ZOOM: f32 = 0.8;
/// Text is never drawn smaller, however far the view is zoomed out.
const MIN_TEXT: f32 = 10.0;
/// How much shows of what is not on the lit way.
const FAINT: f32 = 0.3;
/// The least difference in lightness between a colour and the surface.
const MIN_APART: f32 = 0.15;
/// Diameter of the dot in a box's colour, as on the strips.
const DOT: f32 = 8.0;
/// Size of the minimap.
pub(super) const MINIMAP: Size = Size::new(180.0, 120.0);
/// Space between the minimap and the view's edges.
pub(super) const MINIMAP_MARGIN: f32 = 12.0;

/// A gesture to draw over the graph.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Preview {
    /// A link being made.
    Link { from: Point, to: Point, fate: Fate },
    /// A selection rectangle.
    Rubber(Rect),
}

/// What becomes of the link being made if it ends where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    Joins,
    /// The boxes are joined: their link goes.
    Cuts,
    Refused,
}

impl Fate {
    /// What `verdict` makes of the link.
    pub(super) fn of(verdict: &Verdict) -> Self {
        match verdict {
            Verdict::Connect | Verdict::Replace(_) => Self::Joins,
            Verdict::Disconnect(_) | Verdict::Unwire => Self::Cuts,
            Verdict::Refused(_) => Self::Refused,
        }
    }
}

/// Everything one frame draws.
pub(super) struct Frame {
    pub scene: Rc<Scene>,
    pub viewport: Viewport,
    pub selection: Selection,
    pub preview: Option<Preview>,
    pub levels: BTreeMap<NodeRef, f32>,
    /// The way shown apart, if one is.
    pub lit: Option<Rc<LitPath>>,
    /// The box a link being made would go to.
    pub target: Option<End>,
    /// The channels that carry a mix of their own made in the settings.
    pub own_mixes: BTreeSet<DestinationId>,
    pub grid: bool,
    /// Where the minimap is in the view, when it shows.
    pub minimap: Option<Rect>,
    pub palette: Palette,
    pub stats: Rc<Cell<PaintStats>>,
    /// The language of the words written on the links.
    pub language: Language,
}

fn rgb(color: Rgb) -> Hsla {
    gpui::Rgba {
        r: f32::from(color.r) / 255.0,
        g: f32::from(color.g) / 255.0,
        b: f32::from(color.b) / 255.0,
        a: 1.0,
    }
    .into()
}

/// The colour of a node as the graph can show it: one too close to the
/// surface, such as white on the light theme, gives way to a neutral.
fn seen(color: Rgb, palette: &Palette) -> Hsla {
    let color = rgb(color);
    if (color.l - menu_fill(palette).l).abs() < MIN_APART {
        palette.text_muted
    } else {
        color
    }
}

struct Screen {
    camera: Camera,
    origin: gpui::Point<Pixels>,
}

impl Screen {
    fn at(&self, p: Point) -> gpui::Point<Pixels> {
        let s = self.camera.to_screen(p);
        px_point(self.origin.x + px(s.x), self.origin.y + px(s.y))
    }

    fn rect(&self, r: Rect) -> Bounds<Pixels> {
        let min = self.at(r.min);
        let zoom = self.camera.viewport.zoom;
        Bounds::new(min, size(px(r.width() * zoom), px(r.height() * zoom)))
    }

    fn zoom(&self) -> f32 {
        self.camera.viewport.zoom
    }
}

/// Paint `frame` into `bounds`.
pub(super) fn paint(bounds: Bounds<Pixels>, frame: &Frame, window: &mut Window, cx: &mut App) {
    let view = Size::new(f32::from(bounds.size.width), f32::from(bounds.size.height));
    let screen = Screen {
        camera: Camera::new(frame.viewport, view),
        origin: bounds.origin,
    };
    let visible = screen.camera.visible();
    let mut stats = frame.stats.get();
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        if frame.grid {
            grid(&screen, visible, bounds, &frame.palette, window);
        }
        stats.frames = paint_frames(&screen, visible, frame, window, cx);
        (stats.links, stats.active) = paint_links(&screen, visible, frame, window);
        stats.wires = paint_wires(&screen, visible, frame, window);
        stats.gains = paint_gains(&screen, visible, frame, window, cx);
        stats.nodes = paint_nodes(&screen, visible, frame, window, cx);
        paint_preview(&screen, frame, window);
        if let Some(panel) = frame.minimap {
            minimap(&frame.scene, visible, bounds, panel, &frame.palette, window);
        }
    });
    stats.paints += 1;
    frame.stats.set(stats);
}

/// A corner of `radius` at the view's zoom.
fn corner(screen: &Screen, radius: f32) -> f32 {
    (radius * screen.zoom()).min(radius)
}

fn link_width(screen: &Screen) -> f32 {
    (2.0 * screen.zoom()).clamp(1.0, 4.0)
}

fn stroke_curve(screen: &Screen, curve: &LinkCurve, width: f32, dashed: bool) -> PathBuilder {
    let mut path = PathBuilder::stroke(px(width));
    if dashed {
        path = path.dash_array(&[px(4.0 * width), px(4.0 * width)]);
    }
    path.move_to(screen.at(curve.from));
    path.cubic_bezier_to(
        screen.at(curve.to),
        screen.at(curve.c1),
        screen.at(curve.c2),
    );
    path
}

fn paint_frames(
    screen: &Screen,
    visible: Rect,
    frame: &Frame,
    window: &mut Window,
    cx: &mut App,
) -> usize {
    let mut count = 0;
    for group in frame.scene.visible_frames(visible) {
        count += 1;
        let color = rgb(group.color);
        window.paint_quad(quad(
            screen.rect(group.rect),
            px(corner(screen, radius::LG)),
            color.opacity(0.08),
            px(1.0),
            color.opacity(0.4),
            BorderStyle::Solid,
        ));
        let muted = frame.palette.text_muted;
        let band = group.header();
        let ink = Ink::new(screen, font_size::LABEL, muted);
        let left = band.min.x + spacing::S;
        let room = band.width() - 2.0 * spacing::S;
        write(
            screen,
            left,
            band.center().y,
            room,
            &group.name,
            ink,
            window,
            cx,
        );
    }
    count
}

/// Draw the links in view; returns how many were drawn and how many of
/// them lit by a signal.
fn paint_links(
    screen: &Screen,
    visible: Rect,
    frame: &Frame,
    window: &mut Window,
) -> (usize, usize) {
    let palette = &frame.palette;
    let width = link_width(screen);
    let (mut count, mut active) = (0, 0);
    for link in frame.scene.visible_links(visible) {
        let level = frame.levels.get(&link.from).copied();
        let base = link
            .color
            .map_or(palette.text_muted, |color| seen(color, palette));
        let activity = link_activity(level, link.gain, link.muted);
        let on_way = |lit: &Rc<LitPath>| lit.links.contains(&link.connection);
        let lit = frame.lit.as_ref().map(on_way);
        let (color, extra) = if frame.selection.has_link(link.connection) {
            (palette.shared.accent, 1.5)
        } else if link.muted {
            (palette.text_faint, 0.0)
        } else {
            match activity {
                Activity::Active(strength) => (base, 1.5 * strength),
                Activity::Idle if lit == Some(true) => (base, 1.0),
                Activity::Idle => (base.opacity(0.7), 0.0),
            }
        };
        let color = if lit == Some(false) {
            color.opacity(FAINT)
        } else {
            color
        };
        // Counted once painted: a path that fails to build is not drawn.
        if let Ok(path) = stroke_curve(screen, &link.curve, width + extra, link.muted).build() {
            window.paint_path(path, color);
            count += 1;
            if matches!(activity, Activity::Active(_)) {
                active += 1;
            }
        }
    }
    (count, active)
}

/// Draw the wires in view into the recording and the channels; returns
/// how many were drawn.
fn paint_wires(screen: &Screen, visible: Rect, frame: &Frame, window: &mut Window) -> usize {
    let palette = &frame.palette;
    let width = link_width(screen);
    let mut count = 0;
    for wire in frame.scene.visible_wires(visible) {
        let base = wire
            .color
            .map_or(palette.text_muted, |color| seen(color, palette));
        let level = frame.levels.get(&wire.from).copied();
        let on_way = |lit: &Rc<LitPath>| lit.wires.contains(&(wire.from, wire.to));
        let lit = frame.lit.as_ref().map(on_way);
        let (color, extra) = match link_activity(level, 1.0, false) {
            Activity::Active(strength) => (base, 1.5 * strength),
            Activity::Idle if lit == Some(true) => (base, 1.0),
            Activity::Idle => (base.opacity(0.7), 0.0),
        };
        let color = if lit == Some(false) {
            color.opacity(FAINT)
        } else {
            color
        };
        // Dashed: the channel carries the stream mix, nothing was wired.
        if let Ok(path) = stroke_curve(screen, &wire.curve, width + extra, !wire.own).build() {
            window.paint_path(path, color);
            count += 1;
        }
    }
    count
}

/// The gain of each link in view that is not at 0 dB, and "Pre" on each
/// that reads its source before the fader (a pre-fader send, ADR-0184) or
/// "Pre-FX" before its effects (ADR-0352), written at the middle of its curve. Returns how many were written.
fn paint_gains(
    screen: &Screen,
    visible: Rect,
    frame: &Frame,
    window: &mut Window,
    cx: &mut App,
) -> usize {
    if screen.zoom() < MIN_TITLE_ZOOM {
        return 0;
    }
    let mut count = 0;
    for link in frame.scene.visible_links(visible) {
        let Some(label) = link_label(link.gain, link.tap, frame.language) else {
            continue;
        };
        let on_way = |lit: &Rc<LitPath>| lit.links.contains(&link.connection);
        if !frame.lit.as_ref().is_none_or(on_way) {
            continue;
        }
        tag(
            screen,
            link.curve.at(0.5),
            &label,
            &frame.palette,
            window,
            cx,
        );
        count += 1;
    }
    count
}

/// What the patchbay writes on a link, in `language`: its gain when it
/// is not at 0 dB, after "Pre" when it reads its source before the fader
/// ("Pre", "Pre -6.0 dB") or "Pre-FX" before its effects; nothing on a
/// post-fader link at 0 dB.
pub(super) fn link_label(gain: f32, tap: TapPoint, language: Language) -> Option<String> {
    let unity = (gain - 1.0).abs() < 1e-6;
    let (alone, with_gain) = match tap {
        TapPoint::PostFader => return (!unity).then(|| gain_label(gain, language)),
        TapPoint::PreFader => (Key::SendPre, Key::PatchPreGain),
        TapPoint::PreEffects => (Key::SendPreEffects, Key::PatchPreEffectsGain),
    };
    Some(if unity {
        text(alone, language).to_owned()
    } else {
        let gain = gain_label(gain, language);
        locale::fill(with_gain, language, &[("gain", &gain)])
    })
}

/// A link's gain as the patchbay writes it: "-6.0 dB", "+3.5 dB", or
/// "Silent" in English.
pub(super) fn gain_label(gain: f32, language: Language) -> String {
    if gain <= 0.0 {
        return text(Key::PatchSilent, language).to_owned();
    }
    let db = 20.0 * gain.log10();
    language.number(format!("{db:+.1} dB"))
}

/// Whether a box's node carries a signal: its output port is filled.
fn sounding(frame: &Frame, members: &[NodeRef]) -> bool {
    members.iter().any(|node| {
        frame.levels.get(node).is_some_and(|level| {
            matches!(link_activity(Some(*level), 1.0, false), Activity::Active(_))
        })
    })
}

/// What the box of `node` is, in words.
fn kind(node: &SceneNode, frame: &Frame, language: Language) -> String {
    if let Item::Sink(sink) = node.item {
        let wires = frame.scene.wires().iter();
        let wires = wires.filter(|wire| wire.to == sink).count();
        let own = matches!(sink, Sink::Channel(id) if frame.own_mixes.contains(&id));
        return super::sinks::kind(sink, wires, own, language);
    }
    let key = match node.category {
        // Said above.
        NodeCategory::Sink => Key::PatchKindChannel,
        NodeCategory::Input => Key::PatchKindSource,
        NodeCategory::Bus(BusKind::Monitor) => Key::PatchKindListening,
        NodeCategory::Bus(BusKind::Output) => Key::PatchKindOutput,
        NodeCategory::Bus(_) => Key::PatchKindMix,
        NodeCategory::Track => Key::PatchKindTrack,
        NodeCategory::Processor => Key::PatchKindEffect,
        NodeCategory::Group => Key::PatchKindGroup,
    };
    let count = node.members.len().to_string();
    let kind = locale::fill(key, language, &[("count", &count)]);
    if node.muted {
        locale::fill(Key::PatchKindMuted, language, &[("kind", &kind)])
    } else {
        kind
    }
}

fn paint_nodes(
    screen: &Screen,
    visible: Rect,
    frame: &Frame,
    window: &mut Window,
    cx: &mut App,
) -> usize {
    let mut count = 0;
    for node in frame.scene.visible_nodes(visible) {
        count += 1;
        paint_node(screen, node, frame, window, cx);
    }
    count
}

fn paint_node(screen: &Screen, node: &SceneNode, frame: &Frame, window: &mut Window, cx: &mut App) {
    let palette = &frame.palette;
    let lit = frame.lit.as_ref().is_none_or(|lit| {
        let mut members = node.members.iter();
        let sink = matches!(node.item, Item::Sink(sink) if lit.sinks.contains(&sink));
        sink || members.any(|member| lit.nodes.contains(member))
    });
    let shown = |color: Hsla| {
        if lit {
            color
        } else {
            color.opacity(FAINT)
        }
    };
    let selected = frame.selection.has_item(node.item);
    let aimed = frame.target.is_some_and(|to| match to {
        End::Node(to) => node.members.contains(&to),
        End::Sink(to) => node.item == Item::Sink(to),
    }) && lit;
    let (fill_over, edge, width) = if selected || aimed {
        (palette.selected, palette.lit_edge, 1.5)
    } else if frame.lit.is_some() && lit {
        (palette.raised, palette.control_border, 1.0)
    } else {
        (palette.raised, palette.border, 1.0)
    };
    // Opaque: the links pass behind the boxes.
    window.paint_quad(quad(
        screen.rect(node.rect),
        px(corner(screen, radius::MD)),
        menu_fill(palette).blend(fill_over),
        px(width),
        edge,
        BorderStyle::Solid,
    ));
    paint_words(screen, node, frame, &shown, window, cx);
    let radius = (PORT_RADIUS * screen.zoom()).max(3.0);
    let sounds = sounding(frame, &node.members);
    let output = node.has_output.then(|| node.output_port());
    for (port, output) in [(node.input_port(), false), (output, true)] {
        let Some(port) = port else {
            continue;
        };
        let (inside, ring) = if output && sounds {
            (palette.shared.meter_ok, palette.shared.meter_ok)
        } else if aimed && !output || selected && output {
            (palette.shared.accent, palette.lit_edge)
        } else {
            (menu_fill(palette), palette.text_muted)
        };
        let centre = screen.at(port);
        window.paint_quad(quad(
            Bounds::new(
                px_point(centre.x - px(radius), centre.y - px(radius)),
                size(px(2.0 * radius), px(2.0 * radius)),
            ),
            px(radius),
            if lit { inside } else { menu_fill(palette) },
            px(1.5),
            shown(ring),
            BorderStyle::Solid,
        ));
    }
}

/// The title of a box after the dot of its colour and, near enough, what
/// it is.
fn paint_words(
    screen: &Screen,
    node: &SceneNode,
    frame: &Frame,
    shown: &impl Fn(Hsla) -> Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    if screen.zoom() < MIN_TITLE_ZOOM {
        return;
    }
    let palette = &frame.palette;
    let middle = node.rect.center().y;
    let near = screen.zoom() >= MIN_KIND_ZOOM;
    let title_at = if near {
        middle - NODE_HEIGHT * 0.17
    } else {
        middle
    };
    let mut left = node.rect.min.x + spacing::L;
    if let Some(color) = node.color {
        let dot = Rect::new(
            Point {
                x: left,
                y: title_at - DOT * 0.5,
            },
            DOT,
            DOT,
        );
        let round = px(DOT * 0.5 * screen.zoom());
        window.paint_quad(fill(screen.rect(dot), shown(seen(color, palette))).corner_radii(round));
        left += DOT + spacing::S;
    }
    let room = node.rect.max.x - spacing::L - left;
    let color = if node.muted {
        palette.text_muted
    } else {
        palette.text
    };
    let ink = Ink::new(screen, font_size::BODY, shown(color));
    write(screen, left, title_at, room, &node.title, ink, window, cx);
    if near {
        let ink = Ink::new(screen, font_size::CAPTION, shown(palette.text_muted));
        let said = kind(node, frame, frame.language);
        let at = middle + NODE_HEIGHT * 0.2;
        write(screen, left, at, room, &said, ink, window, cx);
    }
}

fn paint_preview(screen: &Screen, frame: &Frame, window: &mut Window) {
    let accent = frame.palette.shared.accent;
    match &frame.preview {
        Some(Preview::Link { from, to, fate }) => {
            let curve = LinkCurve::between(*from, *to);
            let color = if *fate == Fate::Joins {
                accent
            } else {
                frame.palette.shared.danger
            };
            let width = link_width(screen) + 1.0;
            let dashed = *fate == Fate::Cuts;
            if let Ok(path) = stroke_curve(screen, &curve, width, dashed).build() {
                window.paint_path(path, color);
            }
        }
        Some(Preview::Rubber(rect)) => {
            window.paint_quad(quad(
                screen.rect(*rect),
                px(0.0),
                accent.opacity(0.1),
                px(1.0),
                accent,
                BorderStyle::Solid,
            ));
        }
        None => {}
    }
}

fn grid(
    screen: &Screen,
    visible: Rect,
    bounds: Bounds<Pixels>,
    palette: &Palette,
    window: &mut Window,
) {
    if GRID_LINES * screen.zoom() < MIN_GRID_PIXELS {
        return;
    }
    let color = palette.border.opacity(0.35);
    let mut x = (visible.min.x / GRID_LINES).floor() * GRID_LINES;
    while x <= visible.max.x {
        let at = screen.at(Point {
            x,
            y: visible.min.y,
        });
        window.paint_quad(fill(
            Bounds::new(
                px_point(at.x, bounds.origin.y),
                size(px(1.0), bounds.size.height),
            ),
            color,
        ));
        x += GRID_LINES;
    }
    let mut y = (visible.min.y / GRID_LINES).floor() * GRID_LINES;
    while y <= visible.max.y {
        let at = screen.at(Point {
            x: visible.min.x,
            y,
        });
        window.paint_quad(fill(
            Bounds::new(
                px_point(bounds.origin.x, at.y),
                size(bounds.size.width, px(1.0)),
            ),
            color,
        ));
        y += GRID_LINES;
    }
}

/// The size and the colour of a text at the view's zoom.
#[derive(Clone, Copy)]
struct Ink {
    size: Pixels,
    color: Hsla,
}

impl Ink {
    fn new(screen: &Screen, size: f32, color: Hsla) -> Self {
        let size = px((size * screen.zoom()).clamp(MIN_TEXT, size * 1.5));
        Self { size, color }
    }
}

/// `text` shaped on one line, cut with an ellipsis after `room` pixels.
fn shape(text: &str, room: Pixels, ink: Ink, window: &Window) -> ShapedLine {
    let font = window.text_style().font();
    let run = |len| TextRun {
        len,
        font: font.clone(),
        color: ink.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let system = window.text_system();
    let (text, _) = system.line_wrapper(font.clone(), ink.size).truncate_line(
        SharedString::from(text.to_owned()),
        room,
        "\u{2026}",
        &[],
        TruncateFrom::End,
    );
    let len = text.len();
    system.shape_line(text, ink.size, &[run(len)], None)
}

/// Write `text` from canvas point `x` on, `room` canvas units wide, its
/// middle at `y`.
#[allow(clippy::too_many_arguments)] // where, how wide, what and how
fn write(
    screen: &Screen,
    x: f32,
    y: f32,
    room: f32,
    text: &str,
    ink: Ink,
    window: &mut Window,
    cx: &mut App,
) {
    if screen.zoom() < MIN_TITLE_ZOOM || text.is_empty() {
        return;
    }
    let line = shape(text, px(room * screen.zoom()), ink, window);
    let height = ink.size * 1.4;
    let at = screen.at(Point { x, y });
    let at = px_point(at.x, at.y - height / 2.0);
    let _ = line.paint(at, height, TextAlign::Left, None, window, cx);
}

/// A small tag saying `text`, centred on `middle`, over a link.
fn tag(
    screen: &Screen,
    middle: Point,
    text: &str,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) {
    let ink = Ink::new(screen, font_size::CAPTION, palette.text_muted);
    let line = shape(text, px(200.0), ink, window);
    let height = ink.size * 1.4;
    let at = screen.at(middle);
    let width = line.width() + px(2.0 * spacing::XS);
    let corner = px_point(at.x - width / 2.0, at.y - height / 2.0);
    window.paint_quad(quad(
        Bounds::new(corner, size(width, height)),
        height / 2.0,
        menu_fill(palette),
        px(1.0),
        palette.border,
        BorderStyle::Solid,
    ));
    let start = px_point(corner.x + px(spacing::XS), corner.y);
    let _ = line.paint(start, height, TextAlign::Left, None, window, cx);
}

fn minimap(
    scene: &Scene,
    visible: Rect,
    bounds: Bounds<Pixels>,
    place: Rect,
    palette: &Palette,
    window: &mut Window,
) {
    let map = Minimap::new(
        scene.bounds(),
        visible,
        Size::new(place.width(), place.height()),
    );
    let origin = px_point(
        bounds.origin.x + px(place.min.x),
        bounds.origin.y + px(place.min.y),
    );
    let panel = |r: Rect| {
        Bounds::new(
            px_point(origin.x + px(r.min.x), origin.y + px(r.min.y)),
            size(px(r.width().max(1.0)), px(r.height().max(1.0))),
        )
    };
    window.paint_quad(quad(
        Bounds::new(origin, size(px(place.width()), px(place.height()))),
        px(radius::SM),
        menu_fill(palette),
        px(1.0),
        palette.border,
        BorderStyle::Solid,
    ));
    for node in scene.nodes() {
        window.paint_quad(fill(panel(map.rect(node.rect)), palette.text_muted));
    }
    window.paint_quad(quad(
        panel(map.rect(visible)),
        px(0.0),
        palette.shared.accent.opacity(0.1),
        px(1.0),
        palette.shared.accent,
        BorderStyle::Solid,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pre_fader_link_says_so_and_a_post_fader_one_only_its_gain() {
        let english = Language::English;
        assert_eq!(link_label(1.0, TapPoint::PostFader, english), None);
        assert_eq!(
            link_label(0.5, TapPoint::PostFader, english).as_deref(),
            Some("-6.0 dB")
        );
        assert_eq!(
            link_label(1.0, TapPoint::PreFader, english).as_deref(),
            Some("Pre")
        );
        assert_eq!(
            link_label(0.5, TapPoint::PreFader, english).as_deref(),
            Some("Pre -6.0 dB")
        );
        assert_eq!(
            link_label(0.0, TapPoint::PreFader, english).as_deref(),
            Some("Pre Silent")
        );
        let french = Language::French;
        assert_eq!(
            link_label(0.5, TapPoint::PreFader, french).as_deref(),
            Some("Pré -6,0 dB")
        );
        assert_eq!(
            link_label(0.0, TapPoint::PreFader, french).as_deref(),
            Some("Pré Silence")
        );
        for (language, alone, lowered) in [
            (english, "Pre-FX", "Pre-FX -6.0 dB"),
            (french, "Pré-FX", "Pré-FX -6,0 dB"),
        ] {
            let label = |gain| link_label(gain, TapPoint::PreEffects, language);
            assert_eq!(label(1.0).as_deref(), Some(alone));
            assert_eq!(label(0.5).as_deref(), Some(lowered));
        }
    }
}
