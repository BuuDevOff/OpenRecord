use std::sync::mpsc;

use openrecord_domain::audio_routing::InputId;

use super::*;

/// Gives what is asked of it, and to whom it would tell.
#[derive(Debug, Default)]
struct Asked(Arc<Mutex<Vec<(AnalysisWanted, Arc<dyn SoundListener>)>>>);

#[derive(Debug)]
struct Kept(Arc<Mutex<Vec<(AnalysisWanted, Arc<dyn SoundListener>)>>>);

impl Listening for Kept {}

impl SoundAnalysis for Asked {
    fn listen(
        &self,
        wanted: AnalysisWanted,
        listener: Arc<dyn SoundListener>,
    ) -> Result<Box<dyn Listening>, AnalysisError> {
        let mut asked = self.0.lock().unwrap();
        if asked.len() == 2 {
            return Err(AnalysisError::TooManySounds);
        }
        asked.push((wanted, listener));
        Ok(Box::new(Kept(Arc::clone(&self.0))))
    }
}

fn listen(listener: u32, sound: &str) -> Call {
    Call::Listen {
        listener,
        sound: sound.into(),
        bands: 2,
        wave: 0,
        per_second: 30,
    }
}

fn heard(time_us: u64) -> SoundHeard {
    SoundHeard {
        time_us,
        peak: [3, 4],
        rms: [1, 2],
        bands: vec![5, 6, 7, 8],
        wave: Vec::new(),
    }
}

#[test]
fn one_message_waits_at_most_and_the_next_is_the_newest() {
    let analysis = Asked::default();
    let (outbound, plugin) = mpsc::sync_channel(8);
    let mut listeners = Listeners::default();
    let call = listen(4, "input-3");
    let done = listeners.answer(&call, &analysis, outbound);
    assert_eq!(done, Outcome::Done);
    let (wanted, ear) = analysis.0.lock().unwrap()[0].clone();
    assert_eq!(wanted.sound, SoundChoice::Input(InputId::from_raw(3)));
    assert_eq!((wanted.bands, wanted.wave, wanted.per_second), (2, 0, 30));

    assert!(ear.heard(heard(1)));
    assert!(!ear.heard(heard(2)), "the first still waits");
    let first = plugin.try_recv().unwrap();
    assert!(!ear.heard(heard(3)), "it is being written");
    assert_eq!(
        first.message,
        HostMessage::Spectrum {
            listener: 4,
            time_us: 1,
            peak: vec![3, 4],
            rms: vec![1, 2],
            bands: vec![5, 6, 7, 8],
            wave: vec![],
        }
    );
    assert!(first.payload().is_empty());
    drop(first);
    assert!(ear.heard(heard(4)));
    let next = plugin.try_recv().unwrap();
    assert!(matches!(
        next.message,
        HostMessage::Spectrum { time_us: 4, .. }
    ));
}

#[test]
fn asking_again_or_stopping_ends_what_was_sent_before() {
    let analysis = Asked::default();
    let (outbound, plugin) = mpsc::sync_channel(8);
    let mut listeners = Listeners::default();
    let mut ask = |call: &Call| listeners.answer(call, &analysis, outbound.clone());
    assert_eq!(ask(&listen(0, "")), Outcome::Done);
    assert_eq!(ask(&listen(0, "bus-2")), Outcome::Done);
    let ears: Vec<_> = analysis.0.lock().unwrap().clone();
    assert!(!ears[0].1.heard(heard(1)));
    assert!(ears[1].1.heard(heard(2)));
    drop(plugin.try_recv().unwrap());

    // Refused: the one before goes on.
    let refused = ask(&listen(0, "track-1"));
    assert_eq!(refused, Outcome::Refused(Refusal::OverQuota));
    let refused = ask(&listen(0, "Microphone"));
    assert_eq!(refused, Outcome::Refused(Refusal::Invalid));
    assert!(ears[1].1.heard(heard(3)));
    drop(plugin.try_recv().unwrap());

    let stop = Call::StopListening { listener: 0 };
    assert_eq!(ask(&stop), Outcome::Done);
    assert!(!ears[1].1.heard(heard(4)));
    assert_eq!(ask(&stop), Outcome::Done, "stopping twice is no error");
    assert!(plugin.try_recv().is_err());
}

#[test]
fn a_plugin_that_does_not_read_is_passed_by() {
    let analysis = Asked::default();
    let (outbound, plugin) = mpsc::sync_channel(1);
    outbound.send(HostMessage::Ping { seq: 1 }.into()).unwrap();
    let mut listeners = Listeners::default();
    listeners.answer(&listen(0, ""), &analysis, outbound);
    let ear = Arc::clone(&analysis.0.lock().unwrap()[0].1);
    assert!(!ear.heard(heard(1)));
    drop(plugin.recv().unwrap());
    assert!(ear.heard(heard(2)), "a refusal leaves nothing waiting");
    drop(plugin);
    assert!(!ear.heard(heard(3)));
}

#[test]
fn a_build_without_analysis_says_so() {
    use openrecord_application::ports::sound_analysis::NoSoundAnalysis;
    let (outbound, _plugin) = mpsc::sync_channel(1);
    let refused = Listeners::default().answer(&listen(0, ""), &NoSoundAnalysis, outbound);
    assert_eq!(refused, Outcome::Refused(Refusal::Failed));
}
