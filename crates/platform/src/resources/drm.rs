//! What a process asks of the graphics cards, as Linux drivers tell it in
//! `/proc/<pid>/fdinfo` (ADR-0398).
//!
//! Each file open on a card is one client, named by `drm-client-id`: the
//! same client may be behind several descriptors and counts once. A driver
//! gives, for each engine, the time it worked for the client
//! (`drm-engine-<name>: <n> ns`), or its cycles beside those of the engine
//! (`drm-cycles-<name>`, `drm-total-cycles-<name>`), and the video memory
//! the client holds.
//!
//! Pure code, compiled on Linux and for tests everywhere. Source:
//! <https://docs.kernel.org/gpu/drm-usage-stats.html>.

use std::collections::HashMap;

use super::cpu::clamp_percent;
use super::engines::ProcessEngines;

/// What an engine does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    ThreeD,
    Copy,
    /// Encoding, and engines that encode and decode.
    Encode,
    Decode,
    Other,
}

impl Does {
    /// From the names of amdgpu, i915, xe, nouveau and msm.
    fn named(engine: &str) -> Self {
        match engine {
            "gfx" | "render" | "rcs" | "gpu" | "3d" | "compute" | "ccs" => Self::ThreeD,
            "dma" | "copy" | "bcs" => Self::Copy,
            "enc" | "enc_1" | "video" | "vcs" => Self::Encode,
            "dec" | "jpeg" => Self::Decode,
            _ => Self::Other,
        }
    }
}

/// An engine's counters for one client.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Work {
    /// Nanoseconds, or cycles when `of` is there.
    busy: u64,
    /// The cycles of the engine, for a driver that counts them.
    of: Option<u64>,
    /// How many engines the name stands for; 0 when not said.
    engines: u64,
}

/// One client: the card's address and the client's number.
type ClientId = (String, u64);

/// A client, as one `fdinfo` file tells it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Client {
    engines: HashMap<String, Work>,
    /// Bytes in the card's own memory; `None` for a card without any.
    video_memory: Option<u64>,
}

/// Every client of a process at one moment.
#[derive(Debug, Clone, Default)]
pub(crate) struct Clients(HashMap<ClientId, Client>);

impl Clients {
    /// Whether the process uses a card whose driver tells its work.
    pub(crate) fn tell_work(&self) -> bool {
        self.0.values().any(|client| !client.engines.is_empty())
    }

    /// Add the client of an `fdinfo` file; one that is not a card's is left
    /// out.
    pub(crate) fn add(&mut self, fdinfo: &str) {
        let mut card = "";
        let mut number = None;
        let mut client = Client::default();
        // `drm-resident-vram*` when there is one, else the older names.
        let mut resident = None;
        let mut held = None;
        for (key, value) in fdinfo.lines().filter_map(|line| line.split_once(':')) {
            let Some(key) = key.strip_prefix("drm-") else {
                continue;
            };
            let value = value.trim();
            if key == "pdev" {
                card = value;
            } else if key == "client-id" {
                number = value.parse().ok();
            } else if let Some(name) = key.strip_prefix("engine-capacity-") {
                client.engine(name).engines = first_number(value).unwrap_or(0);
            } else if let Some(name) = key.strip_prefix("engine-") {
                client.engine(name).busy = first_number(value).unwrap_or(0);
            } else if let Some(name) = key.strip_prefix("total-cycles-") {
                client.engine(name).of = first_number(value);
            } else if let Some(name) = key.strip_prefix("cycles-") {
                client.engine(name).busy = first_number(value).unwrap_or(0);
            } else if key.starts_with("resident-vram") {
                add(&mut resident, bytes(value));
            } else if key.starts_with("memory-vram") || key.starts_with("total-vram") {
                held = held.max(bytes(value));
            }
        }
        client.video_memory = resident.or(held);
        if let Some(number) = number {
            self.0.insert((card.to_owned(), number), client);
        }
    }

    /// The video memory of every client; `None` without a card that has
    /// some of its own.
    pub(crate) fn video_memory(&self) -> Option<u64> {
        self.0
            .values()
            .filter_map(|client| client.video_memory)
            .reduce(u64::saturating_add)
    }

    /// How busy each engine was for the process in the `elapsed`
    /// nanoseconds since `earlier`; `None` when no driver tells it.
    pub(crate) fn engines_since(&self, earlier: &Self, elapsed: u64) -> Option<ProcessEngines> {
        if elapsed == 0 || !self.tell_work() {
            return None;
        }
        let mut busy: HashMap<(&str, &str), f64> = HashMap::new();
        for (id, client) in &self.0 {
            let before = earlier.0.get(id);
            for (name, now) in &client.engines {
                // One opened since then began at nothing.
                let then = before
                    .and_then(|client| client.engines.get(name))
                    .copied()
                    .unwrap_or_default();
                let worked = now.busy.saturating_sub(then.busy);
                let whole = match (now.of, then.of) {
                    (Some(now), Some(then)) => now.saturating_sub(then),
                    // Its first cycles have nothing to be compared with.
                    (Some(_), None) => 0,
                    (None, _) => elapsed,
                };
                let whole = whole.saturating_mul(now.engines.max(1));
                if whole > 0 {
                    #[allow(clippy::cast_precision_loss)] // a percentage
                    let percent = worked as f64 * 100.0 / whole as f64;
                    *busy.entry((&id.0, name)).or_default() += percent;
                }
            }
        }
        let most = |does: Does| {
            busy.iter()
                .filter(|((_, name), _)| Does::named(name) == does)
                .map(|(_, percent)| *percent)
                .fold(0.0, f64::max)
        };
        Some(ProcessEngines {
            three_d: clamp_percent(most(Does::ThreeD))?,
            copy: clamp_percent(most(Does::Copy))?,
            video_encode: clamp_percent(most(Does::Encode))?,
            video_decode: clamp_percent(most(Does::Decode))?,
            other: clamp_percent(most(Does::Other))?,
        })
    }
}

impl Client {
    fn engine(&mut self, name: &str) -> &mut Work {
        self.engines.entry(name.to_owned()).or_default()
    }
}

fn add(sum: &mut Option<u64>, more: Option<u64>) {
    if let Some(more) = more {
        *sum = Some(sum.unwrap_or(0).saturating_add(more));
    }
}

/// The number of `123 ns` or `123`.
fn first_number(value: &str) -> Option<u64> {
    value.split_ascii_whitespace().next()?.parse().ok()
}

/// `123`, `123 KiB` or `123 MiB`.
fn bytes(value: &str) -> Option<u64> {
    let unit = match value.split_ascii_whitespace().nth(1) {
        None => 1,
        Some("KiB") => 1024,
        Some("MiB") => 1024 * 1024,
        Some(_) => return None,
    };
    first_number(value)?.checked_mul(unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000_000;

    fn clients(files: &[&str]) -> Clients {
        let mut clients = Clients::default();
        for file in files {
            clients.add(file);
        }
        clients
    }

    fn close(value: f32, expected: f32) -> bool {
        (value - expected).abs() < 0.01
    }

    fn amd(gfx: u64, enc: u64) -> String {
        format!(
            "pos:\t0\nflags:\t02100002\nmnt_id:\t26\nino:\t543\n\
             drm-driver:\tamdgpu\ndrm-client-id:\t91\ndrm-pdev:\t0000:0c:00.0\n\
             drm-memory-vram:\t2048 KiB\ndrm-memory-gtt: \t512 KiB\n\
             drm-engine-gfx:\t{gfx} ns\ndrm-engine-enc:\t{enc} ns\n"
        )
    }

    #[test]
    fn one_client_behind_two_descriptors_counts_once() {
        let first = amd(5 * SECOND, 0);
        let second = amd(5 * SECOND + SECOND / 4, SECOND / 2);
        let (before, now) = (clients(&[&first, &first]), clients(&[&second, &second]));
        let engines = now.engines_since(&before, SECOND).unwrap();
        assert!(close(engines.three_d, 25.0), "{engines:?}");
        assert!(close(engines.video_encode, 50.0), "{engines:?}");
        assert!(close(engines.copy, 0.0));
        assert_eq!(now.video_memory(), Some(2 * 1024 * 1024));
        assert_eq!(now.engines_since(&before, 0), None);
    }

    #[test]
    fn two_clients_of_a_card_add_up_and_a_capacity_shares_the_time() {
        let file = |id: u32, video: u64| {
            format!(
                "drm-driver: i915\ndrm-client-id: {id}\ndrm-pdev: 0000:00:02.0\n\
                 drm-engine-video: {video} ns\ndrm-engine-capacity-video: 2\n\
                 drm-total-system0: 9 MiB\ndrm-resident-system0: 9 MiB\n"
            )
        };
        let before = clients(&[&file(1, 0)]);
        // The second one was opened since.
        let now = clients(&[&file(1, SECOND / 2), &file(2, SECOND / 2)]);
        let engines = now.engines_since(&before, SECOND).unwrap();
        assert!(close(engines.video_encode, 50.0), "{engines:?}");
        // A card that shares the computer's memory has none of its own.
        assert_eq!(now.video_memory(), None);
    }

    #[test]
    fn cycles_are_compared_with_those_of_the_engine() {
        let file = |busy: u64, all: u64| {
            format!(
                "drm-driver: xe\ndrm-client-id: 7\ndrm-pdev: 0000:03:00.0\n\
                 drm-total-vram0: 9 MiB\ndrm-resident-vram0: 5 MiB\n\
                 drm-cycles-rcs: {busy}\ndrm-total-cycles-rcs: {all}\n"
            )
        };
        let before = clients(&[&file(100, 1000)]);
        let now = clients(&[&file(400, 2000)]);
        let engines = now.engines_since(&before, SECOND).unwrap();
        assert!(close(engines.three_d, 30.0), "{engines:?}");
        assert_eq!(now.video_memory(), Some(5 * 1024 * 1024));
    }

    #[test]
    fn a_file_that_is_no_card_or_a_silent_driver_tells_nothing() {
        let other = clients(&["pos: 0\nflags: 02\nmnt_id: 9\n", "drm-driver: nvidia-drm\n"]);
        assert!(!other.tell_work());
        assert_eq!(other.engines_since(&Clients::default(), SECOND), None);
        assert_eq!(other.video_memory(), None);
    }
}
