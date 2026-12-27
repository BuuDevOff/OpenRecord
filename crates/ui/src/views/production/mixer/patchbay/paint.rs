//! Drawing the patchbay: grid, group frames, links, boxes, the gesture
//! in progress and the minimap, in one canvas. Only what the scene's
//! culling keeps in view is drawn.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{
    fill, point as px_point, px, quad, size, App, BorderStyle, Bounds, ContentMask, Hsla,
    PathBuilder, Pixels, SharedString, TextAlign, TextRun, Window,
};
use openrecord_domain::audio_routing::node_editor::scene::{HEADER_HEIGHT, PORT_RADIUS};
use openrecord_domain::audio_routing::node_editor::{
    link_activity, Activity, Camera, LinkCurve, Minimap, NodeCategory, Rect, Scene, Selection, Size,
};
use openrecord_domain::audio_routing::{NodeRef, Point, Rgb, TapPoint, Viewport};

use super::PaintStats;
use crate::locale::{self, text, Key, Language};
use crate::theme::Palette;

/// Canvas units between two grid lines drawn.
const GRID_LINES: f32 = 64.0;
/// Grid lines closer than this on screen are not drawn.
const MIN_GRID_PIXELS: f32 = 12.0;
/// Below this zoom, titles are not drawn.
const MIN_TITLE_ZOOM: f32 = 0.4;
/// Size of the minimap.
pub(super) const MINIMAP: Size = Size::new(180.0, 120.0);
/// Space between the minimap and the view's edges.
pub(super) const MINIMAP_MARGIN: f32 = 12.0;

/// A gesture to draw over the graph.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Preview {
    /// A link being drawn, refused or not where it is.
    Link {
        from: Point,
        to: Point,
        refused: bool,
    },
    /// A selection rectangle.
    Rubber(Rect),
}

/// Everything one frame draws.
pub(super) struct Frame {
    pub scene: Rc<Scene>,
    pub viewport: Viewport,
    pub selection: Selection,
    pub preview: Option<Preview>,
    pub levels: BTreeMap<NodeRef, f32>,
    pub minimap: bool,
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
        grid(&screen, visible, bounds, &frame.palette, window);
        stats.frames = paint_frames(&screen, visible, frame, window, cx);
        (stats.links, stats.active) = paint_links(&screen, visible, frame, window);
        stats.gains = paint_gains(&screen, visible, frame, window, cx);
        stats.nodes = paint_nodes(&screen, visible, frame, window, cx);
        paint_preview(&screen, frame, window);
        if frame.minimap {
            minimap(&frame.scene, visible, bounds, &frame.palette, window);
        }
    });
    stats.paints += 1;
    frame.stats.set(stats);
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
            px(8.0),
            color.opacity(0.08),
            px(1.0),
            color.opacity(0.6),
            BorderStyle::Solid,
        ));
        let muted = frame.palette.text_muted;
        title(screen, group.header(), &group.name, muted, window, cx);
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
        let base = link.color.map_or(palette.text_muted, rgb);
        let activity = link_activity(level, link.gain, link.muted);
        let (color, extra) = if frame.selection.has_link(link.connection) {
            (palette.shared.accent, 1.0)
        } else if link.muted {
            (palette.text_faint, 0.0)
        } else {
            match activity {
                Activity::Active(strength) => (base, 1.5 * strength),
                Activity::Idle => (base.opacity(0.7), 0.0),
            }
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
        let middle = link.curve.at(0.5);
        let band = Rect::new(
            Point {
                x: middle.x - 4.0,
                y: middle.y - HEADER_HEIGHT,
            },
            64.0,
            HEADER_HEIGHT,
        );
        title(screen, band, &label, frame.palette.text_muted, window, cx);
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
    format!("{db:+.1} dB")
}

/// Whether a box's node carries a signal: its output port is filled.
fn sounding(frame: &Frame, members: &[NodeRef]) -> bool {
    members.iter().any(|node| {
        frame.levels.get(node).is_some_and(|level| {
            matches!(link_activity(Some(*level), 1.0, false), Activity::Active(_))
        })
    })
}

fn paint_nodes(
    screen: &Screen,
    visible: Rect,
    frame: &Frame,
    window: &mut Window,
    cx: &mut App,
) -> usize {
    let palette = &frame.palette;
    let mut count = 0;
    for node in frame.scene.visible_nodes(visible) {
        count += 1;
        let (border, border_width) = if frame.selection.has_item(node.item) {
            (palette.shared.accent, 2.0)
        } else {
            (palette.border, 1.0)
        };
        let body = if node.muted {
            palette.raised.opacity(0.6)
        } else {
            palette.raised
        };
        window.paint_quad(quad(
            screen.rect(node.rect),
            px((6.0 * screen.zoom()).min(10.0)),
            body,
            px(border_width),
            border,
            BorderStyle::Solid,
        ));
        let header = Rect::new(node.rect.min, node.rect.width(), HEADER_HEIGHT);
        let tint = node
            .color
            .map_or_else(|| category_tint(node.category, palette), rgb);
        window.paint_quad(fill(
            screen.rect(header).inset(px(border_width)),
            tint.opacity(0.35),
        ));
        title(screen, header, &node.title, palette.text, window, cx);
        let radius = (PORT_RADIUS * screen.zoom()).max(3.0);
        let lit = sounding(frame, &node.members);
        for (port, output) in [(node.input_port(), false), (Some(node.output_port()), true)] {
            let Some(port) = port else {
                continue;
            };
            let well = if output && lit { tint } else { palette.well };
            let centre = screen.at(port);
            window.paint_quad(quad(
                Bounds::new(
                    px_point(centre.x - px(radius), centre.y - px(radius)),
                    size(px(2.0 * radius), px(2.0 * radius)),
                ),
                px(radius),
                well,
                px(1.5),
                tint,
                BorderStyle::Solid,
            ));
        }
    }
    count
}

fn paint_preview(screen: &Screen, frame: &Frame, window: &mut Window) {
    let accent = frame.palette.shared.accent;
    match &frame.preview {
        Some(Preview::Link { from, to, refused }) => {
            let curve = LinkCurve::between(*from, *to);
            let color = if *refused {
                frame.palette.shared.danger
            } else {
                accent
            };
            if let Ok(path) = stroke_curve(screen, &curve, link_width(screen), false).build() {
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

fn category_tint(category: NodeCategory, palette: &Palette) -> Hsla {
    match category {
        NodeCategory::Input => palette.shared.meter_ok,
        NodeCategory::Bus(_) | NodeCategory::Group => palette.shared.accent,
        NodeCategory::Track => palette.shared.meter_warn,
        NodeCategory::Processor => palette.text_muted,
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

fn title(screen: &Screen, band: Rect, text: &str, color: Hsla, window: &mut Window, cx: &mut App) {
    if screen.zoom() < MIN_TITLE_ZOOM || text.is_empty() {
        return;
    }
    let font_size = px((12.0 * screen.zoom()).clamp(8.0, 20.0));
    let line_height = px(HEADER_HEIGHT * screen.zoom());
    let run = TextRun {
        len: text.len(),
        font: window.text_style().font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        font_size,
        &[run],
        None,
    );
    let at = screen.at(Point {
        x: band.min.x + 8.0,
        y: band.min.y,
    });
    let _ = line.paint(at, line_height, TextAlign::Left, None, window, cx);
}

fn minimap(
    scene: &Scene,
    visible: Rect,
    bounds: Bounds<Pixels>,
    palette: &Palette,
    window: &mut Window,
) {
    let map = Minimap::new(scene.bounds(), visible, MINIMAP);
    let origin = px_point(
        bounds.origin.x + bounds.size.width - px(MINIMAP.width + MINIMAP_MARGIN),
        bounds.origin.y + bounds.size.height - px(MINIMAP.height + MINIMAP_MARGIN),
    );
    let panel = |r: Rect| {
        Bounds::new(
            px_point(origin.x + px(r.min.x), origin.y + px(r.min.y)),
            size(px(r.width().max(1.0)), px(r.height().max(1.0))),
        )
    };
    window.paint_quad(quad(
        Bounds::new(origin, size(px(MINIMAP.width), px(MINIMAP.height))),
        px(6.0),
        palette.panel_strong,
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
            Some("Pré -6.0 dB")
        );
        assert_eq!(
            link_label(0.0, TapPoint::PreFader, french).as_deref(),
            Some("Pré Silence")
        );
        for (language, alone, lowered) in [
            (english, "Pre-FX", "Pre-FX -6.0 dB"),
            (french, "Pré-FX", "Pré-FX -6.0 dB"),
        ] {
            let label = |gain| link_label(gain, TapPoint::PreEffects, language);
            assert_eq!(label(1.0).as_deref(), Some(alone));
            assert_eq!(label(0.5).as_deref(), Some(lowered));
        }
    }
}
