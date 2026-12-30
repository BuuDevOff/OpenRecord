use std::sync::Mutex;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Protocol;

use super::*;

/// Answers what the test says, and keeps the channels asked for.
#[derive(Debug, Default)]
struct Fake {
    answers: Mutex<HashMap<String, Viewers>>,
    asked: Mutex<Vec<String>>,
}

impl Fake {
    fn say(&self, channel: &str, viewers: Viewers) {
        self.answers.lock().unwrap().insert(channel.into(), viewers);
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

impl ViewerCounts for Fake {
    fn tells(&self, platform: &PlatformId) -> bool {
        platform.as_str() != "tiktok"
    }

    fn count(&self, _: &PlatformId, channel: &str) -> Viewers {
        self.asked.lock().unwrap().push(channel.into());
        self.answers.lock().unwrap()[channel]
    }
}

fn channel(id: u64, platform: &str, name: &str) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new(platform),
        channel: name.into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    }
}

fn told(viewers: &[PlatformViewers]) -> Vec<(&str, Viewers)> {
    let told = viewers.iter();
    told.map(|of| (of.platform.as_str(), of.viewers)).collect()
}

#[test]
fn channels_are_asked_on_air_only_and_added_up_by_platform() {
    let fake = Arc::new(Fake::default());
    fake.say("nova", Viewers::Live(10));
    fake.say("nova2", Viewers::Live(5));
    fake.say("tube", Viewers::Offline);
    let mut watch = ViewerWatch::new(Arc::clone(&fake) as Arc<dyn ViewerCounts>);
    let mut off = channel(5, "kick", "k");
    off.enabled = false;
    let all = [
        channel(1, "twitch", "nova"),
        channel(2, "youtube", "tube"),
        channel(3, "twitch", "nova2"),
        channel(4, "tiktok", "t"),
        channel(6, "twitch", "nova"),
        channel(7, "custom", "mine"),
        channel(8, "plugin", "relay"),
        off,
    ];
    let start = Instant::now();
    let viewers = watch.look(start, false, &all);
    let offline = Viewers::Offline;
    assert_eq!(
        told(&viewers),
        [
            ("twitch", offline),
            ("youtube", offline),
            ("tiktok", offline)
        ]
    );
    assert_eq!(fake.asked(), Vec::<String>::new(), "nothing off air");

    let viewers = watch.look(start, true, &all);
    assert_eq!(
        told(&viewers),
        [
            ("twitch", Viewers::Live(15)),
            ("youtube", offline),
            ("tiktok", Viewers::Unknown)
        ]
    );
    assert_eq!(fake.asked(), ["nova", "tube", "nova2"]);

    // Again when it is time, YouTube a third as often.
    watch.look(start + PERIOD / 2, true, &all);
    assert_eq!(fake.asked(), Vec::<String>::new());
    watch.look(start + PERIOD, true, &all);
    assert_eq!(fake.asked(), ["nova", "nova2"]);
    watch.look(start + SLOW_PERIOD, true, &all);
    assert_eq!(fake.asked(), ["nova", "tube", "nova2"]);
}

#[test]
fn a_platform_that_does_not_answer_keeps_its_number_for_a_while() {
    let fake = Arc::new(Fake::default());
    fake.say("nova", Viewers::Live(10));
    let mut watch = ViewerWatch::new(Arc::clone(&fake) as Arc<dyn ViewerCounts>);
    let all = [channel(1, "twitch", "nova")];
    let start = Instant::now();
    let mut at = |after: Duration| watch.look(start + after, true, &all)[0].viewers;
    assert_eq!(at(Duration::ZERO), Viewers::Live(10));
    fake.say("nova", Viewers::Unknown);
    assert_eq!(at(PERIOD), Viewers::Live(10));
    assert_eq!(at(KEPT), Viewers::Unknown);
    fake.say("nova", Viewers::Offline);
    assert_eq!(at(KEPT + PERIOD), Viewers::Offline);
}

#[test]
fn a_channel_written_twice_is_counted_once() {
    let fake = Arc::new(Fake::default());
    fake.say("Nova", Viewers::Live(10));
    let mut watch = ViewerWatch::new(Arc::clone(&fake) as Arc<dyn ViewerCounts>);
    let all = [channel(1, "twitch", "Nova"), channel(2, "twitch", " nova ")];
    let viewers = watch.look(Instant::now(), true, &all);
    assert_eq!(told(&viewers), [("twitch", Viewers::Live(10))]);
    assert_eq!(fake.asked(), ["Nova"]);
}
