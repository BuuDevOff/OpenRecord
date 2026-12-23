# Sections 3 and 11, native platform and interface: where it stands

Read at `bcc56c22` on `main`, 2026-12-23. The rows say what the app does, the
decision record or the commit behind it, and what is left. They rest on
the notes of `TASK.md` sections 3 and 11 and on the commits; no test was run again
for this page. Open boxes and what they wait for are in
[`release-review.md`](release-review.md), what only the owner can do in
[`../owner-checks.md`](../owner-checks.md).

The item by item audit that stood here until 2026-12-22, with its test
counts, stays in Git: `git show 4fd3d107:docs/progress/ui-status.md`.

Neither section has an open box. Almost all of it was checked in
headless windows only: the last looks on screen date from the first
rounds.

## 3 Native platform

| Item | State | Evidence | Left |
|---|---|---|---|
| Window, one instance | opens where it was left; a second start brings it forward | ADR-0314, `44670f29`, `6261a2ff`, `e9ba4a1b` | a look on two displays |
| Without a graphics card or an NVIDIA one | scenes composed on WARP, and the next encoder is used | `2bd7295a`, `4f72282b` | nothing on Windows |
| Notifications, shortcuts, keep-awake | toasts carry the app's identity; the computer stays awake while recording or live | ADR-0206, ADR-0247, `7d580ce9`, `62a58e05`, `27b5f331` | an installed copy showing a toast |
| Settings files | versioned, exported, imported and reset; a saved key serves only the destination it was saved for; the last file of an older format is kept, and one that cannot be read is said at the start | ADR-0351, `0916377f`, `c1229655`, `e4d72c96`, `6b6ec4e6`, `91b8f122` | nothing on Windows |
| English and French | every page, and the reasons the services give | ADR-0294, `767079f9`, `466271ba` | a native speaker's reading |
| Screen readers | names and roles are tested in the accessibility tree | ADR-0209 | a real screen reader |

## 11 Interface

| Item | State | Evidence | Left |
|---|---|---|---|
| 11.2 Themes | Dark Glass and Light Glass, translucent or opaque; opaque while Windows' transparency is off | ADR-0157, `db57bf11` | a look on screen |
| 11.3 Components, contrast, focus | text and outlines measured over 517 backdrops; every Production button is a Tab stop; the bell and the window buttons have tooltips | `af41a0b7`, `4dcb5185`, `b7737b88`, `dcdbaeea` | nothing on Windows |
| 11.4, 11.5 Workspace and panels | six panels open in windows of their own and come back, menus and editors fitted to them | ADR-0315, `3520b82c`, `61ff8dac`, `0cfd52d5` | two displays |
| 11.6 Transport bar | frames lost and encoder load are measured | `7bdb4749` | nothing on Windows |
| 11.7 Settings | every category has a page; the start-up scan switch is followed; the keys of the scenes rail and the preview, the graphics card and the threads can be set | ADR-0249, ADR-0345, `2689af5d`, `bec8bc4e`, `4210caa1` | three pages say "Coming later": Privacy (crash reports sent, data retention), Recovery (a folder for repaired copies, how long dismissed recordings stay out of the list, the size of the reserve) and Plugins, which still names the plugins that make sound, in the app since `777a49eb`, beside effects and destinations |
| 11.8 Appearance | scale from 80 to 150 %, motion, layouts | ADR-0095, ADR-0161 | a look on screen |
| 11.9 Marketplace and plugins | installed, updated, taken back and removed in Settings; a signed registry is browsed, and its updates and withdrawals are said; a plugin can be one file | ADR-0290, ADR-0320, ADR-0346, `b6aae00e`, `1298f6e3`, `81ab9c66`, `466350b3` | no public registry exists |
| 11.10 Sizes and keyboard | every page laid out at four sizes and four scales; mixer controls no longer overlap | `d5ef097d` | a real display |

## Never run

- A real screen reader, an input method, two displays, or a display at
  another scale.
- A toast from an installed copy, and a global shortcut pressed on a real
  desktop.
- The later rounds of the interface were never looked at in the app's
  window.
