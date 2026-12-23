//! Components that provide sound (ADR-0342).

use super::*;
use crate::protocol::media::MAX_CHANNELS;

const TONE: &str = include_str!("../../../components/tone.wat");

fn tone() -> Vec<u8> {
    wat::parse_str(TONE).unwrap()
}

/// A component whose `make-sound` is `code`, with memory of its own of
/// `pages` pages and a returned block described at 0.
fn making(pages: u32, code: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(component
          (core module $M
            (memory (export "memory") {pages})
            (func (export "init"))
            (func (export "tick"))
            (func (export "make-sound") (param i32) (result i32) {code}))
          (core instance $m (instantiate $M))
          (func (export "init") (canon lift (core func $m "init")))
          (func (export "tick") (canon lift (core func $m "tick")))
          (func (export "make-sound") (param "ms" u32) (result (tuple u32 u32 (list f32)))
            (canon lift (core func $m "make-sound") (memory (core memory $m "memory")))))"#
    ))
    .unwrap()
}

/// Returns a block of `rate`, `channels` and `samples` zeros from 32 on.
fn block(rate: u32, channels: u32, samples: u32) -> String {
    format!(
        "(i32.store (i32.const 0) (i32.const {rate}))
         (i32.store (i32.const 4) (i32.const {channels}))
         (i32.store (i32.const 8) (i32.const 32))
         (i32.store (i32.const 12) (i32.const {samples}))
         (i32.const 0)"
    )
}

fn until_running(supervisor: &mut Supervisor) {
    poll_until(supervisor, &mut Handler::default(), |_, activity| {
        activity.heartbeats > 0
    });
}

/// Ask for one block and wait until it comes or its plugin stops.
fn one_block(supervisor: &mut Supervisor) -> Option<crate::media::Sound> {
    let media = Arc::clone(supervisor.media());
    let seq = media.want_sound(20).unwrap();
    let started = Instant::now();
    loop {
        match media.take_sound(seq) {
            Ok(Some(sound)) => return Some(sound),
            Ok(None) => {}
            Err(_) => return None,
        }
        assert!(started.elapsed() < PATIENCE, "{:?}", supervisor.state());
        supervisor.poll(&mut Handler::default());
        thread::sleep(Duration::from_millis(1));
    }
}

fn fault_of(bytes: &[u8]) -> Fault {
    let scratch = Scratch::new("component-sound-fault");
    let mut supervisor = supervised(&scratch, bytes, manifest(&[Capability::AudioSource]));
    until_running(&mut supervisor);
    assert_eq!(one_block(&mut supervisor), None);
    let started = Instant::now();
    loop {
        if let PluginState::Crashed { fault, .. } = supervisor.state() {
            return fault;
        }
        assert!(started.elapsed() < PATIENCE, "{:?}", supervisor.state());
        supervisor.poll(&mut Handler::default());
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_component_that_provides_sound_exports_the_function_that_makes_it() {
    let sound = [Capability::AudioSource];
    assert_eq!(checked(&tone(), &sound), Ok(()));
    assert_eq!(
        checked(&alone("", ""), &sound),
        Err(ComponentError::WrongShape)
    );
    // One without the capability may still hold it: it is never called.
    assert_eq!(checked(&tone(), &[]), Ok(()));
    let other = TONE.replace("(result (tuple u32 u32 (list f32)))", "(result u32)");
    assert_eq!(
        checked(&wat::parse_str(other).unwrap(), &sound),
        Err(ComponentError::WrongShape)
    );
}

#[test]
fn a_components_sound_goes_on_from_block_to_block() {
    let scratch = Scratch::new("component-sound");
    let mut supervisor = supervised(&scratch, &tone(), manifest(&[Capability::AudioSource]));
    until_running(&mut supervisor);
    let mut heard = Vec::new();
    for _ in 0..3 {
        let sound = one_block(&mut supervisor).unwrap();
        assert_eq!((sound.sample_rate, sound.channels), (44_100, 1));
        heard.extend(sound.samples);
    }
    assert_eq!(heard.len(), 3 * 882);
    for (at, sample) in (0_u16..).zip(&heard) {
        let phase = f64::from(at) * std::f64::consts::TAU * 1_000.0 / 44_100.0;
        let expected = 0.25 * phase.sin();
        assert!((f64::from(*sample) - expected).abs() < 1e-5, "sample {at}");
    }
    // It still ticks between two blocks.
    let beats = supervisor.activity().heartbeats;
    poll_until(&mut supervisor, &mut Handler::default(), |_, activity| {
        activity.heartbeats > beats + 1
    });
}

#[test]
fn the_largest_block_fits_and_one_too_large_or_of_another_length_stops_it() {
    let scratch = Scratch::new("component-sound-large");
    let largest = making(4, &block(192_000, u32::from(MAX_CHANNELS), 3_840 * 8));
    let mut supervisor = supervised(&scratch, &largest, manifest(&[Capability::AudioSource]));
    until_running(&mut supervisor);
    assert_eq!(one_block(&mut supervisor).unwrap().samples.len(), 30_720);

    assert_eq!(
        fault_of(&making(1, &block(48_000, 2, 1_919))),
        Fault::Protocol
    );
    assert_eq!(
        fault_of(&making(1, &block(48_000, 257, 960))),
        Fault::Protocol
    );
    // Four megabytes: never copied out of the component.
    let huge = fault_of(&making(65, &block(48_000, 2, 1 << 20)));
    assert_eq!(huge, Fault::Exited);
}

#[test]
fn a_component_that_takes_too_long_over_its_sound_is_stopped() {
    let bytes = making(1, "(loop $forever (br $forever)) (i32.const 0)");
    assert_eq!(fault_of(&bytes), Fault::Limit(LimitHit::CallTime));
}
