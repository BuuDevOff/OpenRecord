# ADR-0165: Slideshow sources

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 5, the "Implement sources" list;
  ADR-0026 (the scene model and its file), ADR-0028 (the program preview
  and its inputs), ADR-0061 section 14 (the program canvas), ADR-0139
  (text sources and scene file version 4), ADR-0141 (stinger folders and
  their natural order).
- **Code:** `crates/domain/src/source/slideshow.rs` (`Slideshow`,
  `Slides`, `SlideTransition`, `SlideshowEnd`, `Slideshow::at`),
  `crates/domain/src/scene/check.rs` and `scene/limits.rs`,
  `crates/storage/src/scenes/schema.rs` (file version 5),
  `crates/application/src/ports/program.rs` (`ImageFolderReader`),
  `crates/application/src/services/scene_sources/inputs/slideshow.rs`,
  `crates/application/src/services/program_canvas.rs`
  (`with_image_folders`), `crates/capture/src/image_folder.rs`
  (`ImageFolderLister`), `crates/ui/src/views/production/scenes/`
  (`model.rs`, `slideshow_settings.rs`, `source_settings.rs`); tests
  beside each, `scenes/slideshow_settings_tests.rs` (GPUI's test
  window) and `crates/capture/tests/slideshow_folder.rs`.
- **Supersedes / superseded by:** none.

## Context

The owner's list of sources asks for a slideshow: still images shown one
after the other, from a list of files or a folder, with a duration per
image, a cut or a fade between images, looping or stopping at the end,
and a shuffled order. Image sources already decode one file through
`StillImageLoader` (ADR-0028) on a helper thread of the scene inputs,
which feed both the preview and the program canvas. Nothing new may be
added to the build.

## Decision

1. **A kind of source, as data.** `SourceKind::Slideshow(Slideshow)`
   holds `Slides::Files(paths)` or `Slides::Folder(path)`, `slide_ms`
   (0.5 s to an hour), `SlideTransition::Cut` or `Fade { ms }` (1 ms to
   10 s and at most `slide_ms`), `SlideshowEnd::Loop` or `Stop`, and
   `shuffle`. The collection refuses more than 1000 files, a path that
   is empty, longer than 4096 bytes or holds a control character, and a
   timing outside those limits. A new slideshow has no image, 5 s per
   image, a 0.5 s fade, loops and does not shuffle.
2. **Timing is a pure function.** `Slideshow::at(count, elapsed_ms,
   seed)` says which image shows, which one fades in and how far (per
   mille), and whether a stopping slideshow has ended. Image `i` of the
   play order shows from `i * slide_ms` for `slide_ms`; a fade takes the
   last `ms` of that span, so a slideshow starts on its first image at
   full strength. A stopped slideshow keeps its last image. A shuffled
   loop is a Fisher-Yates permutation drawn from SplitMix64 seeded by
   the seed and the loop's number, so every loop has a new order with
   every image once, and a loop never starts with the image the previous
   one ended with (two images simply alternate). The scene inputs pass
   the time since the input opened on their clock, and a seed from the
   source's id and that start, so each start shuffles anew.
3. **The inputs' clock.** The scene inputs take a `MediaClock`
   (`with_clock`); the program canvas gives them the clock that stamps
   its frames, so recordings and streams follow the program's media
   time. Inputs built without one (the program preview today) start a
   system clock of their own. A slideshow starts again when its
   settings change or when it comes back into the active scene, as every
   input does.
4. **Folders through a port.** The application never reads the disk:
   `ImageFolderReader::list(folder, most)` gives the image files of a
   folder. `ImageFolderLister` in the capture crate reads only the folder
   itself, keeps PNG, JPEG, BMP, GIF and WebP files by extension, and
   sorts them in the natural order the stinger loader uses (ADR-0141), so
   `slide 2` comes before `slide 10`. A folder is listed once, when the
   input opens, on a helper thread. Inputs without a reader say that
   folders are not read in this build; files need nothing more than the
   image loader. Errors never repeat a path or a file name.
5. **Bounded decoding.** Images are decoded one at a time on a helper
   thread, through the same `StillImageLoader` and its limits: only the
   image shown, the one fading in and the next one, and at most three
   stay decoded, so a thousand images cost what three do. The first image
   decoded sets the slideshow's size, scaled down to fit 3840 x 2160 if
   it is larger; every other image is fit inside that size (bilinear,
   premultiplied, aspect kept, centred, transparent bars), so an item
   keeps its size from one image to the next and a fade mixes two frames
   of one size. The fade is mixed on the CPU in premultiplied alpha, in
   256 steps, so it redraws at most 256 times. An image not decoded in
   time leaves the previous one on screen; one that fails is skipped,
   and a slideshow says why only while it shows nothing.
6. **Scene file version 5.** A slideshow is written as `{ "type":
   "slideshow", "slides": { "type": "files", "files": [...] } or {
   "type": "folder", "folder": ... }, "slide_ms", "transition": { "type":
   "cut" } or { "type": "fade", "ms" }, "end": "loop" or "stop",
   "shuffle" }`. Version 4 files hold no slideshow, so the step from 4
   changes nothing; the version moves so that an older build reports a
   newer file instead of setting a slideshow aside as damaged.
7. **The item's menu.** A slideshow's menu shows its image count or its
   folder's name, "Choose images…" (several files, kept in the order the
   dialog gives them) and "Choose folder…", then four entries that each
   show the setting in use and move to the next: Duration (2 s, 3 s,
   5 s, 10 s, 30 s, 1 min), Transition (Fade at 0.5 s, or Cut), At the
   end (Loop or Stop) and Shuffle. Each is one undo step through the
   scene service; a shorter duration shortens a longer fade to it.

## Consequences

- Slideshows of files show in the preview and on the program canvas
  with no change to the app's wiring. Folder slideshows need the app to
  give the canvas (and the preview) an `ImageFolderLister`.
- The fade is mixed on the thread that polls the inputs: at 3840 x 2160
  that is 33 MB of pixels per step on the CPU. The compositors already
  blend layers; a two-layer fade in the compositor would avoid the CPU
  mix and is left for later.
- The bilinear fit is coarse when an image is scaled down by more than
  half; images of one size, the common case, are not resampled.

## Not done here

- The folder is not watched: images added while the slideshow runs show
  the next time it starts.
- No per-image duration, no other transitions (slide, wipe), no
  "restart when shown" or "hide when done" switches, no manual next or
  previous image, no hotkeys.
- The app's wiring of `ImageFolderLister` into the program canvas and
  the preview: `apps/desktop` and the program preview belong to other
  lanes.

## Alternatives considered

- **Decoding every image up front**, as stingers do: simple, but a
  folder of large photos would take gigabytes; a slideshow only ever
  needs two images at once.
- **Listing the folder in the UI and saving the files**: the folder
  would no longer follow its contents, which is why a folder is chosen.
- **Timing by frames counted in the inputs**: the preview and the
  program poll at different rates and would drift apart; a function of
  the clock's time cannot.
- **Each image at its own size**: the item would jump in size at each
  image and a fade would mix frames of different sizes.
