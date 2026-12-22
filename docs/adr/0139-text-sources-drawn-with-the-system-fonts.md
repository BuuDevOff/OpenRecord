# ADR-0139: Text sources drawn with the system fonts

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.2a (source kinds: window, video device and
  text) and the "Implement sources" list; ADR-0026 (the scene model and its
  file), ADR-0028 (the program preview and its inputs), ADR-0061 section
  14 (the program canvas), ADR-0127 (scene file version 2), ADR-0144
  (scene file version 3).
- **Code:** `crates/domain/src/source.rs` (`TextAlign`, `TextOutline`,
  `SourceKind::Text`), `crates/domain/src/scene/check.rs`,
  `crates/storage/src/scenes/schema.rs` (file version 4),
  `crates/application/src/ports/text.rs` (`TextLayout`,
  `TextRasterizer`), `crates/application/src/services/scene_sources/inputs.rs`,
  `crates/application/src/services/program_canvas.rs` (`with_text`),
  `crates/compositor/src/text.rs` (`SystemFontText`),
  `crates/ui/src/views/production/scenes/source_settings.rs` and the
  rail's rename field in `scenes/mod.rs`; tests in
  `crates/compositor/src/text/tests.rs`,
  `crates/application/src/services/scene_sources/inputs/text_tests.rs`,
  `crates/application/src/services/program_canvas/tests.rs`,
  `crates/storage/src/scenes/schema/tests.rs`, the module tests of
  `source_settings.rs` and `scenes/text_edit_tests.rs` (GPUI's test
  window).
- **Supersedes / superseded by:** none.

## Context

Text sources were data since ADR-0026 (text, font size, colour) but
nothing drew them: the preview reported "Text is not drawn yet." and the
item menu said "Not available yet." The owner's list for sources asks for
text with its content, size, colour, alignment and outline, without new
crates.

GPUI shapes and rasterises text for the UI, but its glyph rasteriser is
crate-private and runs with an `App` on the UI thread; the preview and the
program canvas draw on their own threads. GPUI also depends, on every
platform, on `resvg` 0.49 with `usvg`'s `text`, `system-fonts` and
`memmap-fonts` features: SVG text shaped with `harfrust`, the system fonts
found by `fontdb`, glyph fallback, outlines drawn by `tiny-skia`. That
path is already compiled into the app.

## Decision

1. **Data.** `SourceKind::Text` gains `align` (`TextAlign`: left, center,
   right; left by default) and `outline` (`Option<TextOutline>`: a width
   of 1 to 64 pixels and a colour). The collection refuses another width
   (`SourceProblem::TextOutline`). The scene file moves to version 4: a
   text source spells `"align"` and `"outline"` (`null` or `{ "width_px",
   "rgba" }`); the step from version 3 aligns every text left without an
   outline. Both fields are required in a version 4 file.
2. **Port.** `ports::text::TextRasterizer::rasterize(&TextLayout)` returns
   one RGBA8 frame with straight alpha, sized to the text, transparent
   where there is no ink. `TextLayout::of` reads it from a source kind.
   Errors are one sentence for the user and never quote the text; the
   adapter never logs it.
3. **Adapter.** `openrecord_compositor::SystemFontText` writes each line
   as an SVG `<text>` element (XML-escaped, control characters dropped,
   `xml:space="preserve"`), with the families `Segoe UI`, `Helvetica
   Neue`, `Arial`, `DejaVu Sans`, `Liberation Sans`, then `sans-serif`,
   and renders it with `resvg`. The system fonts are loaded once per
   process, on the first text drawn, so on the thread that draws rather
   than the one that builds the app. Layout runs twice: a first pass
   places every line at the left edge and measures its advance box and
   its ink with the outline; a second moves each line by its alignment
   inside the widest one. Lines are 1.2 font sizes apart. The frame covers
   every advance box and every ink box plus one pixel, so nothing is
   clipped and the frame keeps its size whatever letters are typed. An
   outline is the glyphs' stroke, twice its width with round joins,
   painted under the fill, so its whole width shows outside the glyphs.
   `tiny-skia`'s premultiplied pixels are turned back into straight
   alpha, as still images are. A frame past 16,384 pixels a side or 32
   megapixels is refused.
4. **Drawing.** The scene inputs shared by the preview and the program
   canvas draw a text source once on a helper thread, as an image is
   decoded, and again when its settings change; a refusal becomes the
   source's reason. Inputs given no rasterizer keep reporting "Text is not
   drawn yet.", so the preview stays as it was until the app passes one.
   `ProgramCanvas::with_text` gives the program canvas one. The
   compositors then place the frame like any still image.
5. **Menu and editing.** A text item's menu stays as short as a colour
   source's: Edit text…; Alignment, Text color and Outline, each showing
   the setting in use and moving to the next one on a click (left, center,
   right; white, black, violet, yellow, grey; none, thin 2 pixels, thick 6
   pixels in black; a colour or outline set elsewhere reads "Other" and
   starts the list again); and the size, with Larger text and Smaller text
   stepping through 16, 24, 32, 48, 64, 96, 128 and 192 pixels. Edit text…
   opens the one-line field Rename uses on the item's row; a line break is
   written `\n` and a backslash `\\`, so the field gives back exactly the
   text. Enter saves it as one undo step; a refused text keeps the field
   open with the reason.
6. **Dependency.** `resvg` becomes a direct dependency of
   `openrecord-compositor`, at the version and with a subset of the
   features GPUI already builds; `Cargo.lock` gains one edge and no
   package.

## Consequences

- Text renders the same in the preview and in recordings and streams,
  since both draw the same frame. Colour emoji come out in colour through
  `usvg`'s COLR support; such pixels do not carry the fill colour.
- Rendering depends on the fonts installed: the same scene may look
  different on two machines, and on a system with no font at all text is
  refused with "No font is installed to draw text with." The tests check
  coverage properties (inked pixels carry the fill, coverage grows with
  the square of the size, one pitch per line, alignment moves the short
  line, the outline rings the glyphs, no dark fringe over the CPU preview)
  rather than bytes, and skip only where no font is installed; on Windows
  they never skip.
- The text is drawn on the CPU once per change, not per frame; a very
  large text costs one large upload to the GPU compositors.

## Not done here

- Wiring in the app: `services/program_preview.rs` and `apps/desktop`
  were reserved in this round. The preview needs a `text: Option<Arc<dyn
  TextRasterizer>>` in its `Inner` (`None` from `new`), a `with_text`
  builder like the canvas's, and `.with_text(self.text.clone())` after its
  `Inputs::new(..)`; the app then passes `SystemFontText::new()` to the
  preview it builds in `main.rs` and to the `ProgramCanvas` of
  `recording/windows.rs`. Until then the app does not draw text: the
  preview and recordings report "Text is not drawn yet.".
- A multi-line editor (the one-line field writes line breaks as `\n`), a
  font family, bold and italic, and a free colour and size.
- A run on Linux and macOS: the adapter is portable Rust, but its tests
  ran on Windows 11 only.

## Alternatives considered

- **GPUI's text system.** Its rasteriser is private to the crate and tied
  to the UI thread; the canvas and preview threads cannot use it.
- **`ttf-parser` outlines filled by hand.** Also in the build, but it
  would need our own shaping, fallback and font lookup, all of which
  `usvg` already does.
- **DirectWrite on Windows.** A platform API per OS for something the
  portable path does.
