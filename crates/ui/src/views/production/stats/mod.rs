//! The media figures of the Performance panel, the Stats panel of
//! `TASK.md` 13.1e (ADR-0240): frame time and render latency at p50, p95
//! and p99, frames lost by stage, encode latency, audio underruns and the
//! upload, in all and per channel.
//!
//! [`StatsPanel`] reads the [`MediaMeters`] of [`UiServices`] about once
//! a second, only while it is drawn, the panel open in a Production tab on
//! screen, and not wholly under other windows (ADR-0431). Each sample asks for a redraw; a request no render
//! answers by the second tick after it means the panel is gone, and
//! sampling stops until it is drawn again ([`SamplerGate`]). The figures
//! are kept formatted ([`MediaReadout`]), in the language the interface
//! speaks at each sample.
//!
//! The per-channel upload comes from the stream statuses the view already
//! reads ([`super::channels::ChannelList::uploads`]): [`uploads`] draws
//! it under the panel. Nothing here estimates: a figure not measured is a
//! dash.

use std::sync::Arc;
use std::time::Duration;

use gpui::{div, prelude::*, Context, Div, FontWeight, SharedString, Task, Window};
use openrecord_application::ports::resources::{LatencyFigures, MediaMeters, MediaSnapshot};

use super::readout::DASH;
use super::sampling::{SamplerGate, Tick, SAMPLE_PERIOD};
use crate::components::{stat_lines, stat_row, status_pill, StatusTone};
use crate::exposure::ExposedInWindow;
use crate::locale::{fill, language, text, thousandths, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, px};

#[cfg(test)]
mod tests;

/// Height of a section title row.
const SECTION_TITLE: f32 = 24.0;

/// `latency` in milliseconds, to the microsecond.
fn millis(latency: Duration, language: Language) -> String {
    thousandths(latency.as_secs_f64() * 1_000.0, language)
}

/// p50, p95 and p99 of `figures`, as `"4.021 / 5.310 / 12.004 ms"`; a dash
/// without samples.
pub fn quantiles(figures: &LatencyFigures, language: Language) -> String {
    match (figures.p50, figures.p95, figures.p99) {
        (Some(p50), Some(p95), Some(p99)) if figures.count > 0 => fill(
            Key::StatsQuantiles,
            language,
            &[
                ("p50", &millis(p50, language)),
                ("p95", &millis(p95, language)),
                ("p99", &millis(p99, language)),
            ],
        ),
        _ => DASH.to_owned(),
    }
}

/// `bits` per second as `"6.200 Mbit/s"`; a dash for a figure that is not
/// a rate.
pub fn bitrate(bits: f64, language: Language) -> String {
    if !bits.is_finite() || bits < 0.0 {
        return DASH.to_owned();
    }
    let rate = thousandths(bits / 1_000_000.0, language);
    fill(Key::StatsMegabits, language, &[("rate", &rate)])
}

/// The upload of `bytes_per_second`; a dash when not measured.
pub fn upload(bytes_per_second: Option<f64>, language: Language) -> String {
    bytes_per_second.map_or_else(|| DASH.to_owned(), |bytes| bitrate(bytes * 8.0, language))
}

/// The pill beside the dropped frames: none lost reads calm, any loss
/// reads worth watching.
pub fn lost_summary(total: u64, language: Language) -> (SharedString, StatusTone) {
    match total {
        0 => (
            text(Key::StatsNoneLost, language).into(),
            StatusTone::Neutral,
        ),
        1 => (
            text(Key::StatsLostOne, language).into(),
            StatusTone::Warning,
        ),
        _ => (
            fill(
                Key::StatsLostMany,
                language,
                &[("count", &total.to_string())],
            )
            .into(),
            StatusTone::Warning,
        ),
    }
}

/// The media figures, formatted for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaReadout {
    /// Frame time of the program canvas, p50 / p95 / p99.
    pub frame_time: SharedString,
    /// From capture to the composed program frame.
    pub capture_to_output: SharedString,
    /// From capture to the preview on screen.
    pub capture_to_preview: SharedString,
    /// From the frame given to the encoder to its packet.
    pub encode: SharedString,
    /// Frames lost at capture.
    pub lost_capture: SharedString,
    /// Frames lost by the canvas.
    pub lost_canvas: SharedString,
    /// Frames skipped while the encoder was busy.
    pub lost_encoder: SharedString,
    /// Frames the destinations dropped under congestion.
    pub lost_network: SharedString,
    /// Every stage together, as the pill beside the section says it;
    /// `None` until read.
    pub lost_summary: Option<(SharedString, StatusTone)>,
    /// Audio blocks filled with silence for want of data.
    pub audio_underruns: SharedString,
    /// Upload to every destination together.
    pub upload: SharedString,
}

impl Default for MediaReadout {
    /// Nothing read yet: every figure is a dash.
    fn default() -> Self {
        let dash = SharedString::new_static(DASH);
        Self {
            frame_time: dash.clone(),
            capture_to_output: dash.clone(),
            capture_to_preview: dash.clone(),
            encode: dash.clone(),
            lost_capture: dash.clone(),
            lost_canvas: dash.clone(),
            lost_encoder: dash.clone(),
            lost_network: dash.clone(),
            lost_summary: None,
            audio_underruns: dash.clone(),
            upload: dash,
        }
    }
}

impl MediaReadout {
    /// The figures of `snapshot`, said in `language`.
    pub fn from_snapshot(snapshot: &MediaSnapshot, language: Language) -> Self {
        let count = |value: u64| SharedString::from(value.to_string());
        let latency = |figures: &LatencyFigures| SharedString::from(quantiles(figures, language));
        Self {
            frame_time: latency(&snapshot.frame_time),
            capture_to_output: latency(&snapshot.capture_to_output),
            capture_to_preview: latency(&snapshot.capture_to_preview),
            encode: latency(&snapshot.encode),
            lost_capture: count(snapshot.drops.capture),
            lost_canvas: count(snapshot.drops.canvas),
            lost_encoder: count(snapshot.drops.encoder),
            lost_network: count(snapshot.drops.network),
            lost_summary: Some(lost_summary(snapshot.drops.total(), language)),
            audio_underruns: count(snapshot.audio_underruns),
            upload: upload(snapshot.upload_bytes_per_second, language).into(),
        }
    }
}

/// The media figures of the Performance panel, sampled while drawn.
pub struct StatsPanel {
    meters: Arc<dyn MediaMeters>,
    readout: MediaReadout,
    gate: SamplerGate,
    exposed: ExposedInWindow,
    /// The sampling loop; dropping it cancels the loop.
    sampler: Option<Task<()>>,
    /// Samples taken, for the tests.
    #[cfg(test)]
    samples: u64,
}

impl StatsPanel {
    /// The panel over the media meters of [`UiServices`], nothing read
    /// yet.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        Self {
            meters: Arc::clone(&cx.global::<UiServices>().media_meters),
            readout: MediaReadout::default(),
            gate: SamplerGate::default(),
            exposed: ExposedInWindow::default(),
            sampler: None,
            #[cfg(test)]
            samples: 0,
        }
    }

    /// The figures shown.
    #[cfg(test)]
    pub fn readout(&self) -> &MediaReadout {
        &self.readout
    }

    /// Whether the panel samples its meters: it is drawn.
    #[cfg(test)]
    pub fn is_sampling(&self) -> bool {
        self.gate.is_running()
    }

    /// Samples taken so far.
    #[cfg(test)]
    pub fn samples(&self) -> u64 {
        self.samples
    }

    fn spawn_sampler(&self, window: &Window, cx: &mut Context<'_, Self>) -> Task<()> {
        let meters = Arc::clone(&self.meters);
        cx.spawn_in(window, async move |this, cx| loop {
            let tick = this.update(cx, |panel, cx| {
                let seen = panel.exposed.is_seen(cx);
                panel.gate.tick(seen)
            });
            let Ok(Tick::Sample) = tick else {
                break;
            };
            let meters = Arc::clone(&meters);
            let snapshot = cx
                .background_executor()
                .spawn(async move { meters.sample() })
                .await;
            let applied = this.update(cx, |panel, cx| panel.apply(&snapshot, cx));
            if applied.is_err() {
                break;
            }
            cx.background_executor().timer(SAMPLE_PERIOD).await;
        })
    }

    /// Show `snapshot`, and ask for a redraw whatever it holds: the
    /// redraw answered says the panel is still drawn.
    fn apply(&mut self, snapshot: &MediaSnapshot, cx: &mut Context<'_, Self>) {
        #[cfg(test)]
        {
            self.samples += 1;
        }
        self.readout = MediaReadout::from_snapshot(snapshot, language(cx));
        self.gate.redraw_requested();
        cx.notify();
    }
}

impl Render for StatsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // A change redraws the panel, which starts the sampling again.
        let probe = self.exposed.probe(window, cx, |_, cx| cx.notify());
        if self.gate.rendered(self.exposed.is_seen(cx)) {
            self.sampler = Some(self.spawn_sampler(window, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let readout = &self.readout;
        let language = language(cx);
        let row = |id: &'static str, key: Key, value: &SharedString| {
            stat_row(text(key, language), value.clone(), &palette)
                .debug_selector(move || id.to_owned())
        };
        // Three figures are wider than what a name leaves them.
        let times = |id: &'static str, key: Key, value: &SharedString| {
            stat_lines(text(key, language), value.clone(), &palette)
                .debug_selector(move || id.to_owned())
        };
        let pill = readout.lost_summary.as_ref().map(|(label, tone)| {
            status_pill(label.clone(), *tone, &palette)
                .debug_selector(|| "stats-lost-summary".to_owned())
        });
        div()
            .debug_selector(|| "stats-media".to_owned())
            .flex()
            .flex_col()
            .child(
                section(Key::StatsRender, language, &palette)
                    .child(times(
                        "stats-frame-time",
                        Key::StatsFrameTime,
                        &readout.frame_time,
                    ))
                    .child(times(
                        "stats-capture-output",
                        Key::StatsCaptureToOutput,
                        &readout.capture_to_output,
                    ))
                    .child(times(
                        "stats-capture-preview",
                        Key::StatsCaptureToPreview,
                        &readout.capture_to_preview,
                    ))
                    .child(times("stats-encode", Key::StatsEncode, &readout.encode)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        title_row(Key::StatsDropped, language, &palette)
                            .justify_between()
                            .children(pill),
                    )
                    .child(row(
                        "stats-lost-capture",
                        Key::StatsLostCapture,
                        &readout.lost_capture,
                    ))
                    .child(row(
                        "stats-lost-canvas",
                        Key::StatsLostCanvas,
                        &readout.lost_canvas,
                    ))
                    .child(row(
                        "stats-lost-encoder",
                        Key::StatsLostEncoder,
                        &readout.lost_encoder,
                    ))
                    .child(row(
                        "stats-lost-network",
                        Key::StatsLostNetwork,
                        &readout.lost_network,
                    )),
            )
            .child(
                section(Key::StatsAudioUpload, language, &palette)
                    .child(row(
                        "stats-audio-underruns",
                        Key::StatsAudioUnderruns,
                        &readout.audio_underruns,
                    ))
                    .child(row("stats-upload", Key::StatsUpload, &readout.upload)),
            )
            .child(probe)
    }
}

/// The upload of each channel live now, `(name, kbps)` in the user's
/// order, under the panel's figures, said in `language`; nothing while
/// none is live.
pub(super) fn uploads(
    channels: &[(SharedString, u32)],
    language: Language,
    palette: &Palette,
) -> Div {
    let mut list = div().flex().flex_col();
    if channels.is_empty() {
        return list;
    }
    list = list.child(title_row(Key::StatsUploadByChannel, language, palette));
    for (index, (name, kbps)) in channels.iter().enumerate() {
        list = list.child(
            stat_row(
                name.clone(),
                bitrate(f64::from(*kbps) * 1_000.0, language),
                palette,
            )
            .debug_selector(move || format!("stats-upload-{index}")),
        );
    }
    list
}

fn section(title: Key, language: Language, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .child(title_row(title, language, palette))
}

fn title_row(title: Key, language: Language, palette: &Palette) -> Div {
    div().flex().items_center().h(px(SECTION_TITLE)).child(
        div()
            .text_size(px(font_size::CAPTION))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.text_faint)
            .child(text(title, language)),
    )
}
