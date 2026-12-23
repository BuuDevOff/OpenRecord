//! The promise of Instant Delay over the whole Go Live path, with two
//! channels, sound and picture: whatever the user does next, nothing
//! captured since the delay was asked leaves before its time. Each packet
//! of the fake pipeline says when it was captured, so what a channel got
//! is known by its content, never by the times it was sent with.
//!
//! The media clock is simulated and only moves between two looks at the
//! channels, so a loaded machine slows the test down and changes nothing.

use super::*;
use crate::ports::instant_delay::LoweringChoice;

use crate::ports::muxing::Container;
use crate::services::mux_loop::SyncPolicy;
use crate::services::program_output::RecordingTarget;
use crate::services::recording::RecordingOutput;

const S: i64 = 1_000_000_000;

/// What may leave.
#[derive(Debug, Clone, Copy)]
enum Rule {
    /// No delay: everything.
    Live,
    /// What was captured before `boundary`, or `delay` ago.
    Behind { boundary: i64, delay: i64 },
    /// As [`Self::Behind`], and nothing captured since `pressed` however
    /// old it gets.
    Held {
        pressed: i64,
        boundary: i64,
        delay: i64,
    },
}

impl Rule {
    fn allows(self, captured: i64, now: i64) -> bool {
        match self {
            Self::Live => true,
            Self::Behind { boundary, delay } => captured < boundary || captured + delay <= now,
            Self::Held {
                pressed,
                boundary,
                delay,
            } => captured < pressed && Self::Behind { boundary, delay }.allows(captured, now),
        }
    }
}

/// A channel, what it may get now, and what it got.
struct Channel {
    id: DestinationId,
    rule: Rule,
    read: usize,
    /// The newest picture and the newest sound of those read last.
    newest: [i64; 2],
}

struct Proof {
    rig: Rig,
    engine: Arc<FakeEngine>,
    channels: [Channel; 2],
}

impl Proof {
    fn start(seconds: u32) -> Self {
        let engine = Arc::new(FakeEngine::default());
        let rig = rig_launching(
            MemoryStorage::default(),
            None,
            FakeLauncher::with_audio(FakeAudio {
                engine: Arc::clone(&engine),
                tracks: 1,
                recorded: 1,
                streamed: Some(0),
                routed: Some(StreamAudio {
                    tracks: vec![0],
                    streaming: Some(0),
                    default: vec![0],
                    ..StreamAudio::default()
                }),
                plan: None,
            }),
        );
        let public = rig.add_public();
        rig.set_delay(seconds);
        assert_eq!(rig.live.start(), Ok(2));
        rig.wait_live();
        let rule = match i64::from(seconds) * S {
            0 => Rule::Live,
            delay => Rule::Behind {
                boundary: i64::MIN,
                delay,
            },
        };
        let channels = [rig.destination, public].map(|id| Channel {
            id,
            rule,
            read: 0,
            newest: [i64::MIN; 2],
        });
        Self {
            rig,
            engine,
            channels,
        }
    }

    fn now(&self) -> i64 {
        self.rig.clock.now().as_nanos().unwrap()
    }

    /// Capture a frame and its sound at the clock's next time, then look
    /// at what each channel got.
    fn step(&mut self) {
        let index = self.rig.launcher.capture.next_index();
        self.rig.clock.set(FrameRate::FPS_30.pts(index)).unwrap();
        self.engine.feed_until(index * 1_600);
        let stored = || self.rig.delay.hook().status().store.map(|s| s.packets);
        let before = stored();
        assert_eq!(self.rig.launcher.capture.feed(1), 1);
        if let Some(before) = before {
            wait_until("the store to take the frame", || {
                stored().is_none_or(|now| now > before)
            });
        }
        // Time for the scheduler to run: later does no harm.
        std::thread::sleep(Duration::from_millis(5));
        self.look(None);
    }

    /// Check what each channel got since the last look, by its rule, or by
    /// `also` while a command goes through.
    fn look(&mut self, also: Option<Rule>) {
        let now = self.now();
        for channel in &mut self.channels {
            for (video, captured) in self.rig.transport.contents(channel.id.get(), channel.read) {
                assert!(
                    channel.rule.allows(captured, now)
                        || also.is_some_and(|rule| rule.allows(captured, now)),
                    "{} captured at {captured} left by {now}, under {:?}",
                    if video { "a picture" } else { "a sound" },
                    channel.rule,
                );
                channel.newest[usize::from(!video)] = captured;
                channel.read += 1;
            }
        }
    }

    fn run(&mut self, seconds: i64) {
        for _ in 0..seconds * 30 {
            self.step();
        }
    }

    fn run_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..60 * 30 {
            if done(self) {
                return;
            }
            self.step();
        }
        panic!("a minute of stream without {what}");
    }

    fn output(&self, index: usize) -> OutputState {
        self.shown(index).output
    }

    fn shown(&self, index: usize) -> crate::ports::instant_delay::DestinationDelayReadout {
        let shown = self.rig.delay.destinations();
        let id = self.channels[index].id;
        *shown.iter().find(|d| d.destination == id).unwrap()
    }

    /// Send `command`, wait until both channels show it, and hold them to
    /// `rule` from then on.
    fn command(&mut self, command: DelayCommand, rule: Rule) {
        assert_eq!(self.rig.delay.command(command, true), Ok(()));
        let taken = |shown: OutputState, target: StreamDelay| match command {
            DelayCommand::Target(asked) => target == asked,
            DelayCommand::ReturnToLive => target.is_off(),
            DelayCommand::EmergencyProtection => shown == OutputState::ProtectedFallback,
        };
        wait_until("the command to reach both channels", || {
            [0, 1].into_iter().all(|index| {
                let shown = self.shown(index);
                taken(shown.output, shown.target)
            })
        });
        self.look(Some(rule));
        for channel in &mut self.channels {
            channel.rule = rule;
        }
    }

    fn reach(&mut self, seconds: u32, boundary: i64) {
        let rule = Rule::Behind {
            boundary,
            delay: i64::from(seconds) * S,
        };
        let target = StreamDelay::from_seconds(seconds).unwrap();
        self.command(DelayCommand::Target(target), rule);
    }

    /// Until both channels play, and got a picture and a sound captured
    /// since `since`.
    fn plays(&mut self, since: i64) {
        self.run_until("both channels playing", |proof| {
            [0, 1].into_iter().all(|index| {
                proof.output(index) == OutputState::Delayed
                    && proof.channels[index].newest.iter().all(|got| *got > since)
            })
        });
    }

    fn status_of(&self, index: usize) -> LinkStatus {
        // The interface polls the status, which closes what played out.
        let _ = self.rig.live.status();
        let statuses = self.rig.streaming.statuses();
        let id = self.channels[index].id;
        statuses
            .iter()
            .find(|status| status.destination == id)
            .unwrap()
            .status
    }

    /// Lose the connection of a channel, until it is back.
    fn drop_connection(&mut self, index: usize) {
        let id = self.channels[index].id.get();
        let connects = self.rig.transport.connects(id);
        self.rig.transport.drop_connection(id);
        self.run_until("the connection back", |proof| {
            proof.rig.transport.connects(id) > connects
        });
        self.rig.wait_live();
    }

    /// Stop a channel alone as `stop` says, or plainly, and start it again.
    /// Nothing it gets from now on was public for its new viewers.
    fn restart(&mut self, index: usize, stop: Option<DelayedStop>) {
        let id = self.channels[index].id;
        let stopped = match stop {
            Some(stop) => self.rig.live.stop_delayed(stop, Some(id)),
            None => self.rig.live.stop_destination(id),
        };
        assert_eq!(stopped, Ok(()));
        self.run_until("the channel to stop", |proof| {
            proof.status_of(index) == LinkStatus::Stopped
        });
        assert_eq!(self.rig.live.start_destination(id), Ok(()));
        self.rig.wait_live();
    }
}

#[allow(clippy::too_many_lines)] // one stream, from its start to its end
#[test]
fn nothing_captured_since_the_delay_leaves_early_whatever_the_user_does_next() {
    let mut proof = Proof::start(0);
    // Live, then a delay in the middle.
    proof.run(2);
    let live = proof.now() - S;
    assert!(
        proof
            .channels
            .iter()
            .all(|c| c.newest.iter().all(|got| *got > live)),
        "both stream live, with sound"
    );
    let boundary = proof.now() + 1;
    proof.reach(2, boundary);
    proof.plays(boundary);
    // Raised, then lowered little by little.
    proof.reach(4, boundary);
    let raised = proof.now() - 2 * S;
    proof.plays(raised);
    proof.rig.delay.set_lowering(LoweringChoice {
        gradual: true,
        save_skipped: false,
    });
    proof.reach(2, boundary);
    proof.run(2);
    proof.rig.delay.set_lowering(LoweringChoice::default());
    // A connection lost and found, a channel stopped and started again.
    proof.drop_connection(0);
    proof.restart(1, None);
    let restarted = proof.now();
    proof.plays(restarted);

    // Emergency protection as the other connection is lost (the first had
    // its one quick retry), and that channel stopped in every way and
    // started again during it.
    let public = proof.channels[1].id.get();
    let connects = proof.rig.transport.connects(public);
    proof.rig.transport.drop_connection(public);
    proof.run_until("the connection lost", |proof| {
        !proof
            .rig
            .transport
            .dropping
            .lock()
            .unwrap()
            .contains(&public)
    });
    let pressed = proof.now() + 1;
    proof.command(
        DelayCommand::EmergencyProtection,
        Rule::Held {
            pressed,
            boundary,
            delay: 2 * S,
        },
    );
    proof.run(3);
    assert!(
        proof.rig.transport.connects(public) > connects,
        "it is back"
    );
    proof.restart(1, Some(DelayedStop::Finish));
    proof.run(3);
    proof.restart(1, Some(DelayedStop::SaveRemaining));
    proof.run(4);
    assert!(proof.rig.delay.holds_back());

    // A delay ends it, then back to live, and protected again.
    proof.reach(3, boundary);
    let resumed = proof.now();
    proof.plays(resumed);
    proof.command(DelayCommand::ReturnToLive, Rule::Live);
    proof.run_until("both channels live", |proof| {
        let live = proof.now() - S;
        proof
            .channels
            .iter()
            .all(|channel| channel.newest.iter().all(|got| *got > live))
    });
    let boundary = proof.now() + 1;
    proof.reach(1, boundary);
    proof.plays(boundary);

    // The end plays to the last moment before it was asked, no further.
    let end = proof.now();
    assert_eq!(
        proof.rig.live.stop_delayed(DelayedStop::Finish, None),
        Ok(())
    );
    wait_until("the countdown", || {
        proof.rig.delay.readout().countdown.is_some()
    });
    for _ in 0..4 * 30 {
        if !matches!(proof.rig.live.status(), LiveStatus::Live { .. }) {
            break;
        }
        // The capture closes with the stream.
        let index = proof.rig.launcher.capture.next_index();
        proof.rig.clock.set(FrameRate::FPS_30.pts(index)).unwrap();
        proof.rig.launcher.capture.feed(1);
        std::thread::sleep(Duration::from_millis(10));
        proof.look(None);
    }
    wait_until("the stream to end", || {
        matches!(proof.rig.live.status(), LiveStatus::Ready { problem: None })
    });
    proof.look(None);
    for channel in &proof.channels {
        let newest = channel.newest;
        assert!(
            newest.iter().all(|got| *got <= end),
            "{newest:?} past the end at {end}"
        );
    }
}

/// The recording is the program as it happens, and joins and leaves the
/// stream's encoder without a break in the delay.
#[test]
fn a_recording_during_the_delay_is_not_delayed_and_does_not_disturb_it() {
    let mut proof = Proof::start(2);
    proof.plays(0);
    proof
        .rig
        .outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    let started = proof.now();
    for _ in 0..90 {
        proof.step();
        assert_eq!(proof.output(0), OutputState::Delayed);
        assert_eq!(proof.output(1), OutputState::Delayed);
    }
    let report = proof.rig.outputs.stop_recording().expect("it stops");
    // It begins at a keyframe; its last frame is the one just captured.
    assert!(report.sent > 90 - 15, "{} frames recorded", report.sent);
    proof.plays(started);
    assert_eq!(proof.rig.live.stop(), Ok(()));
}
