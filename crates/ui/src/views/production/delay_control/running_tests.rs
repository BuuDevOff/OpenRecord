//! The menu while a stream is delayed (ADR-0300): how a lower delay is
//! reached, and the ways the stream or one channel stops with content its
//! viewers did not see.

use openrecord_application::ports::instant_delay::{DelayedStop, LoweringChoice};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_domain::ids::DestinationId;

use super::*;

/// A delayed stream to two channels, and the stops asked of it.
struct Stream {
    readout: Mutex<DelayReadout>,
    channels: Vec<DestinationDelayReadout>,
    lowering: Mutex<LoweringChoice>,
    stops: Mutex<Vec<(DelayedStop, Option<DestinationId>)>>,
    refuse: bool,
}

impl Stream {
    fn new(readout: DelayReadout, channels: usize, refuse: bool) -> Arc<Self> {
        let channels = (1..=channels)
            .map(|id| DestinationDelayReadout {
                destination: DestinationId::from_raw(u64::try_from(id).unwrap()),
                target: readout.target,
                current: readout.current,
                output: readout.state.output,
                below_minimum: None,
            })
            .collect();
        Arc::new(Self {
            readout: Mutex::new(readout),
            channels,
            lowering: Mutex::default(),
            stops: Mutex::default(),
            refuse,
        })
    }
}

impl InstantDelayControl for Stream {
    fn readout(&self) -> DelayReadout {
        *self.readout.lock().unwrap()
    }
    fn command(&self, _command: DelayCommand, _confirmed: bool) -> Result<(), DelayCommandError> {
        Ok(())
    }
    fn lowering(&self) -> LoweringChoice {
        *self.lowering.lock().unwrap()
    }
    fn set_lowering(&self, choice: LoweringChoice) {
        *self.lowering.lock().unwrap() = choice;
    }
    fn destinations(&self) -> Vec<DestinationDelayReadout> {
        self.channels.clone()
    }
}

impl GoLive for Stream {
    fn status(&self) -> LiveStatus {
        LiveStatus::Live {
            destinations: self.channels.len(),
        }
    }
    fn start(&self) -> Result<usize, LiveError> {
        Err(LiveError::Busy)
    }
    fn stop(&self) -> Result<(), LiveError> {
        Ok(())
    }
    fn retry(&self, _destination: DestinationId) -> Result<(), LiveError> {
        Ok(())
    }
    fn stop_delayed(
        &self,
        stop: DelayedStop,
        destination: Option<DestinationId>,
    ) -> Result<(), LiveError> {
        if self.refuse {
            return Err(LiveError::NotLive);
        }
        self.stops.lock().unwrap().push((stop, destination));
        Ok(())
    }
}

/// The view over `stream`, its menu open.
fn open_menu(stream: &Arc<Stream>) -> (VisualTestContext, Entity<QuickDelay>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        instant_delay: Some(Arc::clone(stream) as Arc<dyn InstantDelayControl>),
        live: Arc::clone(stream) as Arc<dyn GoLive>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: crate::theme::ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(800.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 5);
    let quick = control(&view, &mut cx);
    cx.update(|window, cx| quick.update(cx, |control, cx| control.toggle_menu(window, cx)));
    frames(&mut cx, 2);
    (cx, quick)
}

fn choose(cx: &mut VisualTestContext, quick: &Entity<QuickDelay>, entry: Entry) {
    cx.update(|window, cx| quick.update(cx, |control, cx| control.choose(entry, window, cx)));
    frames(cx, 2);
}

fn entries(cx: &VisualTestContext, quick: &Entity<QuickDelay>) -> Vec<Entry> {
    quick.read_with(cx, |control, _| control.entries())
}

#[test]
fn a_stream_that_plays_out_says_the_time_left() {
    let mut finishing = readout(OutputState::Stopping, ProtectionState::Active);
    let words =
        |readout: &DelayReadout, language| shown(readout, DelayUnit::Seconds, language).words;
    assert_eq!(words(&finishing, Language::English), "Stopping");
    finishing.countdown = Some(Duration::from_millis(44_200));
    assert_eq!(words(&finishing, Language::English), "Finishing, 45 s left");
    assert_eq!(
        words(&finishing, Language::French),
        "Fin du direct, 45\u{a0}s restantes"
    );
}

#[test]
fn a_delay_lowered_little_by_little_says_the_time_it_still_takes() {
    let mut lowering = readout(OutputState::CatchingUp, ProtectionState::Active);
    let words =
        |readout: &DelayReadout, language| shown(readout, DelayUnit::Seconds, language).words;
    assert_eq!(words(&lowering, Language::English), "Lowering to 90 s");
    lowering.catch_up_left = Some(Duration::from_secs(270));
    assert_eq!(
        words(&lowering, Language::English),
        "Lowering to 90 s, about 270 s left"
    );
    assert_eq!(
        words(&lowering, Language::French),
        "Baisse à 90\u{a0}s, encore 270\u{a0}s environ"
    );
}

#[test]
fn only_a_delayed_stream_offers_how_the_delay_goes_down_and_how_it_stops() {
    for output in [OutputState::Disabled, OutputState::Armed] {
        let stream = Stream::new(readout(output, ProtectionState::Off), 1, false);
        let (cx, quick) = open_menu(&stream);
        let entries = entries(&cx, &quick);
        assert!(!entries.contains(&Entry::Finish), "{output:?}");
        assert!(!entries.contains(&Entry::Gradual), "{output:?}");
    }
    let delayed = readout(OutputState::Delayed, ProtectionState::Active);
    let (cx, quick) = open_menu(&Stream::new(delayed, 1, false));
    let one = entries(&cx, &quick);
    for entry in [
        Entry::Gradual,
        Entry::SaveSkipped,
        Entry::Finish,
        Entry::SaveAndStop,
    ] {
        assert!(one.contains(&entry), "{entry:?}");
    }
    assert!(!one.contains(&Entry::FinishChannel(0)), "one channel alone");
    assert_eq!(one.last(), Some(&Entry::Emergency));

    // Each of several channels stops alone too.
    let (cx, quick) = open_menu(&Stream::new(delayed, 2, false));
    let two = entries(&cx, &quick);
    assert!(two.contains(&Entry::FinishChannel(1)));
    assert!(two.contains(&Entry::SaveChannel(1)));

    // While it plays out, it is stopped sooner or saved, not finished again.
    let mut finishing = readout(OutputState::Stopping, ProtectionState::Active);
    finishing.countdown = Some(Duration::from_secs(9));
    let (cx, quick) = open_menu(&Stream::new(finishing, 1, false));
    let left = entries(&cx, &quick);
    assert!(!left.contains(&Entry::Finish));
    assert!(left.contains(&Entry::SaveAndStop));
}

#[test]
fn the_switches_of_a_lower_delay_reach_the_delay_and_the_menu_stays_open() {
    let stream = Stream::new(
        readout(OutputState::Delayed, ProtectionState::Active),
        1,
        false,
    );
    let (mut cx, quick) = open_menu(&stream);
    choose(&mut cx, &quick, Entry::Gradual);
    assert!(stream.lowering().gradual);
    choose(&mut cx, &quick, Entry::SaveSkipped);
    assert_eq!(
        stream.lowering(),
        LoweringChoice {
            gradual: true,
            save_skipped: true
        }
    );
    choose(&mut cx, &quick, Entry::Gradual);
    assert!(!stream.lowering().gradual);
    assert!(quick.read_with(&cx, |control, _| control.is_open()));
}

#[test]
fn the_stops_reach_the_stream_or_the_channel_asked() {
    let stream = Stream::new(
        readout(OutputState::Delayed, ProtectionState::Active),
        2,
        false,
    );
    let (mut cx, quick) = open_menu(&stream);
    for entry in [
        Entry::Finish,
        Entry::SaveAndStop,
        Entry::FinishChannel(1),
        Entry::SaveChannel(0),
    ] {
        choose(&mut cx, &quick, entry);
        cx.run_until_parked();
    }
    let channel = |id| Some(DestinationId::from_raw(id));
    assert_eq!(
        *stream.stops.lock().unwrap(),
        [
            (DelayedStop::Finish, None),
            (DelayedStop::SaveRemaining, None),
            (DelayedStop::Finish, channel(2)),
            (DelayedStop::SaveRemaining, channel(1)),
        ]
    );
    assert!(!quick.read_with(&cx, |control, _| control.is_open()));
}

#[test]
fn a_stop_the_stream_refuses_opens_the_menu_on_why() {
    let stream = Stream::new(
        readout(OutputState::Delayed, ProtectionState::Active),
        1,
        true,
    );
    let (mut cx, quick) = open_menu(&stream);
    choose(&mut cx, &quick, Entry::Finish);
    cx.run_until_parked();
    frames(&mut cx, 2);
    quick.read_with(&cx, |control, _| {
        assert!(control.is_open());
        let notice = control.notice().expect("why");
        assert!(notice.contains("no stream is running"), "{notice}");
    });
}
