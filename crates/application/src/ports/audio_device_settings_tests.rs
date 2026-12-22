//! Tests of the device report's parts: the state of an input, the buffer
//! sizes offered and the stand-in without devices.

use super::*;

const LATENCY: Duration = Duration::from_millis(30);

fn range(min: u32, max: u32, step: u32, default: u32) -> BufferSizeRange {
    BufferSizeRange {
        sample_rate: 48_000,
        min_frames: min,
        max_frames: max,
        step_frames: step,
        default_frames: default,
    }
}

fn frames(choice: &BufferChoice) -> Vec<u32> {
    match choice {
        BufferChoice::Offered { sizes, .. } => sizes.iter().map(|size| size.frames).collect(),
        BufferChoice::Refused(reason) => panic!("refused: {reason}"),
    }
}

fn current(choice: &BufferChoice) -> u32 {
    match choice {
        BufferChoice::Offered { current, .. } => current.frames,
        BufferChoice::Refused(reason) => panic!("refused: {reason}"),
    }
}

#[test]
fn the_state_of_an_input_follows_its_source_and_its_device() {
    use EndpointState::{Active, Disabled, NotPresent, Unplugged};
    use InputDeviceState::{Gone, Opening, Present, Reconnecting};
    let cases = [
        (SourceStatus::Starting, Some(Active), Opening),
        (SourceStatus::Starting, None, Opening),
        (SourceStatus::Running, Some(Active), Present),
        (SourceStatus::Reconnecting, Some(Active), Reconnecting),
        (SourceStatus::Reconnecting, Some(Unplugged), Gone),
        (SourceStatus::Reconnecting, Some(NotPresent), Gone),
        (SourceStatus::Reconnecting, Some(Disabled), Gone),
        (SourceStatus::Reconnecting, None, Gone),
    ];
    for (status, endpoint, expected) in cases {
        assert_eq!(
            input_device_state(status, endpoint),
            expected,
            "{status:?} with {endpoint:?}"
        );
    }
}

#[test]
fn a_device_without_a_range_offers_no_size_and_says_why() {
    let choice = buffer_choice(None, BufferRole::Input, None, LATENCY);
    assert_eq!(choice, BufferChoice::Refused(BufferSizeError::RangeUnknown));
    assert_eq!(choice.current_index(), None);
    let broken = range(480, 96, 96, 480);
    assert_eq!(
        buffer_choice(Some(&broken), BufferRole::Output, None, LATENCY),
        BufferChoice::Refused(BufferSizeError::InvalidRange)
    );
}

#[test]
fn every_size_of_a_short_range_is_offered_with_the_default_current() {
    let choice = buffer_choice(
        Some(&range(96, 480, 96, 480)),
        BufferRole::Output,
        None,
        LATENCY,
    );
    assert_eq!(frames(&choice), [96, 192, 288, 384, 480]);
    assert_eq!(current(&choice), 480);
    assert_eq!(choice.current_index(), Some(4));
}

#[test]
fn a_chosen_size_is_current_and_one_no_longer_accepted_gives_way_to_the_default() {
    let device = range(96, 480, 96, 480);
    let chosen = buffer_choice(Some(&device), BufferRole::Output, Some(192), LATENCY);
    assert_eq!(current(&chosen), 192);
    assert_eq!(chosen.current_index(), Some(1));
    // 200 is not a step of this device: the default is used instead.
    let stale = buffer_choice(Some(&device), BufferRole::Output, Some(200), LATENCY);
    assert_eq!(current(&stale), 480);
}

#[test]
fn an_input_is_offered_no_size_longer_than_the_engine_latency() {
    // 30 ms at 48 kHz is 1440 frames.
    let device = range(480, 2400, 480, 1920);
    let input = buffer_choice(Some(&device), BufferRole::Input, None, LATENCY);
    assert_eq!(frames(&input), [480, 960, 1440]);
    // The default is too long for an input: the shortest size is used.
    assert_eq!(current(&input), 480);
    match &input {
        BufferChoice::Offered { default, .. } => assert_eq!(*default, None),
        BufferChoice::Refused(reason) => panic!("refused: {reason}"),
    }
    // The same device as the monitor's output keeps every size.
    let output = buffer_choice(Some(&device), BufferRole::Output, None, LATENCY);
    assert_eq!(frames(&output), [480, 960, 1440, 1920, 2400]);
    assert_eq!(current(&output), 1920);
}

#[test]
fn an_input_whose_shortest_buffer_is_too_long_is_refused_with_the_reason() {
    let device = range(2400, 4800, 2400, 2400);
    let choice = buffer_choice(Some(&device), BufferRole::Input, None, LATENCY);
    assert_eq!(
        choice,
        BufferChoice::Refused(BufferSizeError::LongerThanEngineLatency {
            period: Duration::from_millis(50),
            latency: LATENCY,
        })
    );
}

#[test]
fn a_long_range_of_small_steps_is_thinned_to_evenly_spaced_sizes() {
    // A shared-mode range: 128 to 480 frames in steps of 16, 23 sizes.
    let device = range(128, 480, 16, 480);
    let choice = buffer_choice(Some(&device), BufferRole::Input, Some(208), LATENCY);
    let offered = frames(&choice);
    assert_eq!(offered.first(), Some(&128));
    assert_eq!(offered.last(), Some(&480));
    assert!(offered.contains(&208), "{offered:?}");
    assert!(offered.len() <= MAX_OFFERED_BUFFER_SIZES + 2, "{offered:?}");
    assert!(offered.windows(2).all(|pair| pair[0] < pair[1]));
    for size in &offered {
        assert_eq!((size - 128) % 16, 0, "{size} is a step of the device");
    }
    assert_eq!(current(&choice), 208);

    // A range of a million sizes is offered as quickly, the latency
    // bound found without walking it.
    let wide = range(1, 1_000_000, 1, 480);
    let choice = buffer_choice(Some(&wide), BufferRole::Input, None, LATENCY);
    let offered = frames(&choice);
    assert_eq!(offered.first(), Some(&1));
    assert_eq!(offered.last(), Some(&1440));
    assert!(offered.contains(&480));
}

#[test]
fn without_devices_the_report_and_a_change_say_why() {
    let devices = NoAudioDeviceSettings;
    assert!(matches!(
        devices.report(),
        Err(AudioDeviceError::Unsupported(_))
    ));
    assert!(matches!(
        devices.set_buffer_size(SourceKey(1), Some(480)),
        Err(BufferChangeError::Device(AudioDeviceError::Unsupported(_)))
    ));
}

#[test]
fn a_report_names_its_inputs() {
    let report = AudioDeviceReport {
        inputs: vec![InputDevice {
            source: SourceKey(7),
            label: "Mic".into(),
            state: InputDeviceState::Present,
            buffer: BufferChoice::Refused(BufferSizeError::RangeUnknown),
            shared: None,
            monitor_latency: None,
        }],
        monitor: MonitorReport::Off,
    };
    assert_eq!(report.label(SourceKey(7)), Some("Mic"));
    assert_eq!(report.label(SourceKey(8)), None);
}
