# Sections 7, 8 and 9, output, recovery and multistream: where it stands

Read at `bcc56c22` on `main`, 2026-12-23. The rows say what the app does, the
decision record or the commit behind it, and what is left. They rest on
the notes of `TASK.md` sections 7 to 9 and on the commits; no test was run again
for this page. Open boxes and what they wait for are in
[`release-review.md`](release-review.md), what only the owner can do in
[`../owner-checks.md`](../owner-checks.md).

The item by item audit that stood here until 2026-12-22, with its test
counts, stays in Git: `git show 4fd3d107:docs/progress/output-status.md`.

Recording, streaming, recovery and accounts are in the app, on NVENC,
on another card's encoder, on Microsoft's or on software AV1. Section 8
and section 9 have no open box. What is open waits for an AMD or Intel
card, or another application watching the camera.

## 7 Encoding and files

| Item | State | Evidence | Left |
|---|---|---|---|
| 7.1, 7.2 Encoders | NVENC, then the graphics card's encoder through Media Foundation, then Microsoft's, then rav1e at a smaller size | ADR-0018, ADR-0324, ADR-0330, `2bd7295a`, `d0532b1b` | an AMD and an Intel card |
| VP9 | recordings alone, in MKV and WebM, on Microsoft's encoder beside the program, 1280×720 at 30 fps at most; VP8 is written and left out | ADR-0343, `3dc2c7ea`, `ee804120` | a graphics card's VP9 encoder, a slower processor |
| A chosen card, threads and colours | Settings > Advanced and Video | ADR-0345, `4210caa1`, `d26accf0` | a computer with two cards |
| 7.3 Rate control | the same settings for every encoder; rav1e's are decoded by ffmpeg, and no longer overflow on a still picture | `dde0af0f`, `20867992`, `8121fc9f` | an encode on NVENC with saved settings |
| 7.4 Sound codecs | AAC, Opus, FLAC and PCM | ADR-0310 | nothing on Windows |
| 7.5 Containers | fragmented MP4, MP4, MOV, MKV and WebM, each checked before the start; every part of a split recording is converted | ADR-0070, ADR-0264, `8925600b`, `ede11541` | a file finished in the running app |
| 7.6 One encode shared, or one of its own | a channel that asks for something else gets its own encoder | ADR-0262, ADR-0321, `72d37a4d` | two encoders on the NVIDIA card |
| 7.7 End of an output | a stream ends, saying why, when every channel failed for a minute or when its capture or encoder failed; a recording that stops on its own, missing sound and an encoder that does not keep up are told in a notification | `49055a2e`, `95dca753`, `8496a0ac`, `c1052fdc`, `61de5d4b`, `96af5b1a` | nothing on Windows |
| 7.8 Files checked | ffprobe and ffmpeg on Windows and on the Linux runner | `3981fd60` (run 51093168010, which failed on another test) | nothing on Windows |
| 7.9 Virtual camera | draws the Program with its filters and transitions; the installer ships the component | ADR-0273, `0bb49c0c`, `f2b1af2e` | another application watching it |

## 8 Recording and Smart Recovery

| Item | State | Evidence | Left |
|---|---|---|---|
| 8.1 Start, pause, split, name, canvases | in the app; pause is not offered while live | ADR-0321, `6b548722` | any of it pressed in the window on a hardware encoder |
| 8.2 Crash safety | recordings stay fragmented and synced until they are finished | ADR-0012, ADR-0013 | a real power cut |
| 8.3 Replay | 15 seconds of packets by default; shares the store of the Instant Delay | ADR-0121, `edbb49bc` | nothing on Windows |
| 8.4, 8.5 Disk space | two levels and a reserve; a full disk ends the recording with its file whole, under the app's own launcher too; a reserve of another size has no page yet | ADR-0084, `fbc72f69`, `712b4830` | a disk that really fills up |
| 8.6 Recovery | scan, repair to a copy, dismissal, and a repair that keeps the stop level free; a finished recording the user moved is not reported; a folder for the copies has no page yet | ADR-0025, ADR-0126, `281e7fea`, `b75ed1df` | nothing on Windows |
| 8.7 Library | indexed in the data folder; a file being written is not deleted | ADR-0322, `b6364855`, `92484972` | the real Recycle Bin |

## 9 Multistream and accounts

| Item | State | Evidence | Left |
|---|---|---|---|
| 9.2 RTMP, RTMPS, SRT, WHIP | behind one port, with certificates verified and bounded reconnects | ADR-0023, ADR-0312, `4016d6d0`, `cf67b8ee` | any server that is not on this computer |
| 9.3 Keys and accounts | the Windows store was tried on a hosted machine only; a removed destination's account is revoked | `39113968` (run 51110085398), `84a2ae18` | a registered application for each platform |
| 9.4, 9.5 Channels | each has its canvas, codec, rate, sound, delay and status; a failed one says why and what to do, and one removed in Settings leaves the air | ADR-0321, `24dbb245`, `a18be149`, `4ee8bc16` | a real platform |
| 9.6 Fan-out, relay, upload | one encode for those that share it; the upload speed and the relay are in Settings | `1c52ad0c`, `42df66c8` | nothing on Windows |
| 9.7 A slow or refused channel | the others go on | `814098ac` | nothing on Windows |
| 9.8 Titles and terms | sent to Twitch, YouTube, Kick and X once the stream runs; the platforms' rules were read on their own pages | ADR-0341, ADR-0348, `978ae3b1`, `aad39cc8`, `5dbaf5c5` | a real account |

## Never run

- An AMD or Intel encoder, two encoders at once on NVENC, and NVENC with
  every repair of these rounds.
- A recording in VP9 from the app's window, and a card chosen on a
  computer with two.
- Any streaming platform, any server not on this computer, any sign-in
  with a real account.
- The virtual camera in another application, a disk that fills up, a
  power cut, the Windows Recycle Bin.
