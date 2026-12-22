//! One device open for several inputs at different buffer sizes
//! (ADR-0296).
//!
//! In shared mode each input has a stream of its own on the device, so
//! none is refused. But the device keeps one short period at a time: a
//! second stream that asks for another one is opened at the device's
//! default (ADR-0201). The report says so rather than give the chosen
//! size as the one in use.

use openrecord_application::ports::audio::{BufferSize, StreamFormat, StreamMode};
use openrecord_application::ports::audio_device_settings::SharedBuffer;
use openrecord_application::ports::audio_engine::{AudioEngineMetrics, SourcePlan};

/// How the stream of `source` runs when it was given another size than
/// `chosen` because another input of `sources` has the same device open
/// at its own; `None` when it runs as chosen or is alone on its device.
pub(super) fn shared_buffer(
    source: &SourcePlan,
    chosen: Option<BufferSize>,
    sources: &[SourcePlan],
    metrics: &AudioEngineMetrics,
) -> Option<SharedBuffer> {
    if source.mode != StreamMode::Capture {
        return None;
    }
    let chosen = chosen?;
    let own = metrics.sources.iter().find(|m| m.key == source.key)?;
    let endpoint = own.endpoint.as_ref()?;
    let runs_at = period_of(own.format.as_ref()?)?;
    if same(runs_at, chosen) {
        return None;
    }
    metrics
        .sources
        .iter()
        .filter(|m| m.key != source.key && m.endpoint.as_ref() == Some(endpoint))
        .filter(|m| {
            sources
                .iter()
                .any(|s| s.key == m.key && s.mode == StreamMode::Capture)
        })
        .filter_map(|m| period_of(m.format.as_ref()?))
        .find(|other| !same(*other, runs_at) && !same(*other, chosen))
        .map(|other| SharedBuffer { runs_at, other })
}

/// Whether two sizes last as long, whatever rate they are counted at.
fn same(a: BufferSize, b: BufferSize) -> bool {
    a.duration().abs_diff(b.duration()) < std::time::Duration::from_micros(50)
}

/// The period of `format` in frames; `None` when it is not known.
fn period_of(format: &StreamFormat) -> Option<BufferSize> {
    let nanos = format.device_period.as_nanos();
    let frames = (nanos * u128::from(format.sample_rate) + 500_000_000) / 1_000_000_000;
    let frames = u32::try_from(frames).ok().filter(|frames| *frames > 0)?;
    Some(BufferSize {
        frames,
        sample_rate: format.sample_rate,
    })
}
