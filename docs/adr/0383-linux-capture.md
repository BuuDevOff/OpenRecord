# ADR-0383: Linux capture: X11, the portal with PipeWire, and V4L2

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0006 (capture port), ADR-0107 (region capture), ADR-0140
  (window identity), ADR-0167 (capability report).
- **Code:** `crates/capture/src/linux/`, `crates/capture/tests/x11_live.rs`,
  `crates/capture/tests/portal_live.rs`, `crates/capture/tests/v4l2_live.rs`.

## Context

Linux desktops come in two kinds. X11 lets a program list and read every
monitor and window. Wayland lets it do neither: the desktop's portal asks the
user, and the pictures of what was chosen come through PipeWire. Cameras are the
same on both, through the kernel.

Open Record must start where any of these is missing, and say in one sentence
why it cannot capture. The capture port lists sources before one is opened, and
a scene finds its source again by its identifier.

## Decision

1. **X11 with `x11rb`**, the protocol in Rust, already in the build. Monitors
   from RandR, windows from the window manager's list, pictures through shared
   memory or over the connection, windows from the picture Composite keeps, so
   that what covers them does not show. The pointer comes from XFixes and is
   drawn by this crate.
2. **Wayland with `ashpd` and the installed `libpipewire`.** `ashpd` speaks to
   the portal. The library is loaded when a capture needs it, with a small
   hand-written interface: 18 functions, seven structures and four parameters,
   held by tests to what the C headers give.
3. **Numbered places for the portal's sources**, `linux.portal.display:1`,
   `linux.portal.window:2`. A place is given a source by the user the first time
   it is opened and keeps it. The list always ends with one place of each kind
   still to choose. This keeps the port as it is: sources have identifiers
   before they are opened, and a scene can hold several.
4. **The restore token is kept**, so that a source is asked for once and not at
   each launch. It stands for the user's consent: it lives in a file only the
   user can read, and is never logged. The application gives the path.
5. **One portal session for each source**, shared by all its captures, each with
   its own rate, region and pointer. The user is asked once, the desktop shows
   one sign, and a picture is copied once.
6. **A refusal is for one opening.** The port never answers `Denied`, which the
   application takes as final. Captures that waited for the same dialog are
   refused with it.
7. **An ended source is closed, not lost.** The application opens a lost device
   again by itself, which could show a dialog nobody asked for.
8. **The way is chosen once**, by the session: the portal on Wayland, the server
   on X11, the other when the first is not there. Xwayland does not count as
   X11: its desktop is black. A refusal in the portal is never gone around.
9. **V4L2 with `libc`** and the kernel's structures written out. The list comes
   from sysfs and udev's notes, without opening a device. YUYV, UYVY, NV12,
   I420, RGB and Motion JPEG are read, with the conversion video files already
   use.
10. **CPU frames only.** Buffers in graphics memory (DMA-BUF) are not asked for:
    desktops copy into shared memory for programs that do not.

## Consequences

- No system library is linked: the only shared objects a test program needs are
  those of the C runtime.
- Each frame costs a copy from the desktop's memory, and one to the GPU later.
  4K at 60 pictures a second copies about 2 GB a second.
- On Wayland the user cannot pick from a list inside Open Record. The names of
  what was chosen are not known: sources are "Chosen screen 1".
- Some portals never remember: that of wlroots only does with
  `XDPW_PERSIST_MODE=permanent`. There the user is asked at each launch.
- On Wayland a screen's place is known only while it is captured, so a region of
  the desktop can be located only then.
- Full-screen games have no source of their own on Linux.
- Cameras behind the multi-planar interface, and formats of ten bits or H.264,
  are not read.

## Alternatives considered

- **The `pipewire` crate:** maintained and complete, but it links the library:
  Open Record would not start without it.
- **A PipeWire protocol crate in Rust** (`pipewire-native` 0.2): its own notes
  say that video streams are still to be done.
- **GStreamer:** much more to install and to load for one stream.
- **One "Choose a screen" source only:** simplest, but a scene could then hold
  one screen, and an identifier would mean another source each time.
- **The `v4l` crate:** one more dependency for 14 requests.

## Verification

Run on 2026-12-28. Nothing here ran on a computer with a screen, a graphics card
or a real camera.

- **X11:** Xvfb with openbox, in a Debian 12 container. Pixel checks of a window
  of known colours through both ways of reading, resizing, minimizing and
  closing, a window whose frame alone is hidden, the pointer, regions, two
  monitors and one taken away, a broken connection, the rate.
- **Portal and PipeWire:** sway without a screen, xdg-desktop-portal 1.22,
  xdg-desktop-portal-wlr 0.9 and PipeWire, in a Debian sid container, with a
  script in the place of the user. A screen and a window with their true colours,
  resizing, a region, a shared stream, a kept choice, a refusal, a window closed,
  PipeWire ended, the rate. Without `libpipewire` the program started and gave
  the sentence.
- **V4L2:** the kernel's virtual camera on a GitHub runner, in six formats.
- **By unit tests only:** the pointer sent beside the pictures and pictures cut
  to a part (GNOME and KDE do both), and Motion JPEG.
