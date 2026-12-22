# HDR10 clips

Three pictures of 256 × 64 at 10 frames a second, 10-bit 4:2:0, BT.2020
primaries and matrix, PQ, limited range, without loss. Four bars of 64
pixels hold one Y'CbCr code each:

| Bar | Y'  | Cb  | Cr  | What it is                                   |
|-----|-----|-----|-----|----------------------------------------------|
| 1   | 64  | 512 | 512 | black                                        |
| 2   | 573 | 512 | 512 | 203 cd/m², HDR reference white (BT.2408)     |
| 3   | 674 | 512 | 512 | 600 cd/m², the MaxCLL the HEVC clip states   |
| 4   | 400 | 400 | 450 | a green                                      |

Written for these tests with FFmpeg 9.1 from its own `color` and `geq`
sources, no outside picture: `hdr10_hevc.mp4` with libx265 (mastering
display 1000 cd/m², MaxCLL 600, MaxFALL 200), `hdr10_vp9.webm` with
libvpx-vp9 and `hdr10_av1.mp4` with libaom, both without light levels.
