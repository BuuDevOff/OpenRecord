# Platform logos

Monochrome brand marks for the streaming platforms in the destination
catalog. The UI (`crates/ui/src/assets.rs`) compiles in the marks whose
file name matches a catalog id and draws each one in white, or in black
when white would not reach 3:1, on the Simple Icons colour below;
platforms without a mark show a monogram instead.

Compiled in (catalog ids): cloudflare, dailymotion, facebook, instagram,
kick, mixcloud, niconico, odnoklassniki, sinaweibo, steam, telegram,
tiktok, twitch, vimeo, x, youtube. Kept but not compiled in, because
their platform is not in the catalog yet: bilibili, kuaishou,
picartodottv, rumble, vk. Catalog platforms with a monogram: LinkedIn,
Huya, Douyu, Restream, Amazon IVS and Owncast (not in Simple Icons
16.40.0).

## Source and licence

- Source: [Simple Icons](https://simpleicons.org) 16.40.0, files taken
  unmodified from the npm package `simple-icons@16.40.0` (`icons/<slug>.svg`)
  through the jsDelivr CDN on 2026-12-12 (`telegram.svg` later the same
  day).
- Licence of the SVG files: CC0-1.0, the package's licence; none of the
  files listed here carries a licence of its own in the package's
  `data/simple-icons.json` (no file with another licence was taken;
  PeerTube's mark, under CC-BY-SA-4.0, was left out).
- The marks themselves are trademarks of their owners. CC0 covers the
  drawing, not the trademark: each brand's own guidelines apply, and the
  marks are used only to identify the platform a destination streams to.
  Open Record is not affiliated with or endorsed by these companies.

## Files

| File | Brand | Simple Icons colour | Guidelines |
| --- | --- | --- | --- |
| `bilibili.svg` | Bilibili | `#00A1D6` | none published in Simple Icons |
| `cloudflare.svg` | Cloudflare | `#F38020` | [brand guidelines](https://www.cloudflare.com/trademark/) |
| `dailymotion.svg` | Dailymotion | `#0A0A0A` | none published in Simple Icons |
| `facebook.svg` | Facebook | `#0866FF` | [brand guidelines](https://about.meta.com/brand/resources/facebook/logo) |
| `instagram.svg` | Instagram | `#FF0069` | [brand guidelines](https://about.meta.com/brand/resources/instagram) |
| `kick.svg` | Kick | `#53FC19` | none published in Simple Icons |
| `kuaishou.svg` | Kuaishou | `#FF4906` | [brand guidelines](https://www.kuaishou.com/official/material-lib) |
| `mixcloud.svg` | Mixcloud | `#5000FF` | [brand guidelines](https://www.mixcloud.com/about) |
| `niconico.svg` | niconico | `#231815` | none published in Simple Icons |
| `odnoklassniki.svg` | Odnoklassniki | `#EE8208` | none published in Simple Icons |
| `picartodottv.svg` | Picarto.TV | `#1DA456` | none published in Simple Icons |
| `rumble.svg` | Rumble | `#85C742` | none published in Simple Icons |
| `sinaweibo.svg` | Sina Weibo | `#E6162D` | none published in Simple Icons |
| `steam.svg` | Steam | `#000000` | [brand guidelines](https://partner.steamgames.com/doc/marketing/branding) |
| `telegram.svg` | Telegram | `#26A5E4` | none published in Simple Icons |
| `tiktok.svg` | TikTok | `#000000` | none published in Simple Icons |
| `twitch.svg` | Twitch | `#9146FF` | [brand guidelines](https://brand.twitch.tv) |
| `vimeo.svg` | Vimeo | `#1AB7EA` | [brand guidelines](https://press.vimeo.com/brand-guidelines) |
| `vk.svg` | VK | `#0077FF` | [brand guidelines](https://vk.com/brand) |
| `x.svg` | X | `#000000` | [brand guidelines](https://about.x.com/en/who-we-are/brand-toolkit) |
| `youtube.svg` | YouTube | `#FF0000` | [brand guidelines](https://www.youtube.com/howyoutubeworks/resources/brand-resources/#logos-icons-and-colors) |

Not in Simple Icons as of this version, so shown with a monogram:
Trovo, DLive, Huya, Douyu, SOOP (AfreecaTV), CHZZK, Restream, Owncast,
Nimo TV and LinkedIn.
