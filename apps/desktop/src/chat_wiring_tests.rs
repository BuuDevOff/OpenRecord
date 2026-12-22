//! The chat as the composition root wires it: no chat server is contacted
//! at startup, the panel's join reaches the Twitch adapter, and the app
//! writes nothing to Twitch. The Twitch adapter
//! is pointed at a listener on the loopback interface; no real server is
//! contacted.

use std::io::ErrorKind;
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};
use openrecord_streaming::chat::TwitchChatConfig;

use super::*;

const WAIT: Duration = Duration::from_secs(10);

/// A listener on the loopback interface that never answers, and the
/// Twitch adapter pointed at it.
fn loopback_twitch() -> (TcpListener, Arc<dyn ChatProvider>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    listener.set_nonblocking(true).expect("non-blocking");
    let port = listener.local_addr().expect("its address").port();
    let twitch = TwitchChat::new(TwitchChatConfig {
        host: "127.0.0.1".to_owned(),
        port,
        connect_timeout: Duration::from_secs(5),
        reconnect_delay: Duration::from_millis(50),
        max_reconnect_delay: Duration::from_millis(200),
        ..TwitchChatConfig::default()
    });
    (listener, Arc::new(twitch))
}

fn connections(listener: &TcpListener) -> usize {
    let mut count = 0;
    loop {
        match listener.accept() {
            Ok(_) => count += 1,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return count,
            Err(error) => panic!("accept failed: {error}"),
        }
    }
}

fn twitch_destination(id: u64, channel: &str) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new("twitch"),
        channel: channel.to_owned(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    }
}

#[test]
fn the_app_reads_twitch_chat_in_the_system_time_zone() {
    let services = with_chat(UiServices::in_memory());
    let platforms: Vec<String> = services
        .chat_providers
        .iter()
        .map(|provider| provider.platform().as_str().to_owned())
        .collect();
    assert_eq!(platforms, ["twitch"]);
    let capabilities = services.chat_providers[0].capabilities();
    assert!(capabilities.read);
    assert!(!capabilities.write, "Twitch is read anonymously");
    let now = UnixMillis::from_millis(1_797_923_130_000);
    assert_eq!(
        services.local_clock.utc_offset_minutes(now),
        openrecord_platform::clock::utc_offset_minutes(now.as_millis())
    );
    #[cfg(windows)]
    assert!(services.local_clock.utc_offset_minutes(now).is_some());
}

#[test]
fn startup_contacts_no_chat_server_and_opening_the_chat_does() {
    let (listener, twitch) = loopback_twitch();
    let services = with_chat_providers(UiServices::in_memory(), vec![twitch]);
    services
        .destinations
        .upsert(twitch_destination(1, "nova"))
        .expect("saved");
    // Whatever time goes by, the composed services join nothing.
    thread::sleep(Duration::from_millis(200));
    assert_eq!(connections(&listener), 0, "no connection at startup");
    assert_eq!(services.chat.channels().len(), 0);

    // What the chat panel does as the user opens it.
    let destinations = services.destinations.list().expect("listed");
    let report = services
        .chat
        .join_destinations(&services.chat_providers, &destinations);
    assert_eq!(report.joined, 1);
    let deadline = Instant::now() + WAIT;
    while connections(&listener) == 0 {
        assert!(Instant::now() < deadline, "the adapter connected");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(services.chat.channels().len(), 1);

    // The app cannot write to Twitch: the target is read-only and a send
    // reaches no server.
    services.chat.sync_joined_destinations(&destinations);
    let targets = services.chat.targets();
    assert_eq!(targets.len(), 1);
    assert!(!targets[0].target.can_send);
    assert!(services
        .chat
        .select_target(DestinationId::from_raw(1))
        .is_err());
    // Nothing is chosen, so a send goes nowhere.
    assert!(services.chat.send("hello").is_err());

    services.chat.leave_all();
    assert_eq!(services.chat.channels().len(), 0);
}
