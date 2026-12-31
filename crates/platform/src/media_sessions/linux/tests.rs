//! The players of a bus of the tests' own, never the desktop's.

use std::sync::mpsc::channel;

use super::*;
use crate::dbus::test_bus::TestBus;

const PATIENCE: Duration = Duration::from_secs(20);

struct About(&'static str);

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl About {
    #[zbus(property)]
    fn identity(&self) -> String {
        self.0.into()
    }
}

struct Player {
    status: &'static str,
    title: &'static str,
    position: i64,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.status.into()
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.position
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        let value = |value: Variant<'static>| OwnedVariant::try_from(value).unwrap();
        HashMap::from([
            ("xesam:title".into(), value(Variant::from(self.title))),
            (
                "xesam:artist".into(),
                value(Variant::from(vec!["One", "Two"])),
            ),
            ("mpris:length".into(), value(Variant::from(9_000_000_i64))),
        ])
    }
}

#[test]
fn a_player_is_told_as_it_comes_changes_and_goes() {
    let bus = TestBus::start();
    let (sender, told) = channel();
    let tell = move |playing: Option<NowPlaying>| {
        let _ = sender.send(playing);
    };
    let watch = watch(Box::new(tell), bus.bus()).unwrap();
    assert_eq!(told.recv_timeout(PATIENCE).unwrap(), None);
    let player = Player {
        status: "Playing",
        title: "First",
        position: 3_000_000,
    };
    let service = zbus::block_on(async {
        bus.serve("org.mpris.MediaPlayer2.test")
            .serve_at(PATH, About("Test player"))
            .serve_at(PATH, player)
            .build()
            .await
            .unwrap()
    });
    let playing = told.recv_timeout(PATIENCE).unwrap().unwrap();
    assert_eq!(playing.player, "Test player");
    assert_eq!(playing.title, "First");
    assert_eq!(playing.artist, "One, Two");
    assert_eq!(playing.position, Duration::from_secs(3));
    assert_eq!(playing.length, Duration::from_secs(9));
    assert!(playing.playing && playing.art.is_none());

    zbus::block_on(async {
        let server = service.object_server();
        let player = server.interface::<_, Player>(PATH).await.unwrap();
        let mut now = player.get_mut().await;
        now.status = "Paused";
        now.playback_status_changed(player.signal_emitter())
            .await
            .unwrap();
    });
    assert!(!told.recv_timeout(PATIENCE).unwrap().unwrap().playing);
    zbus::block_on(service.close()).unwrap();
    assert_eq!(told.recv_timeout(PATIENCE).unwrap(), None);
    drop(watch);
    // The thread ends, and what it told through with it.
    assert!(told.recv_timeout(PATIENCE).is_err());
}

#[test]
fn a_picture_is_read_from_a_file_and_from_nowhere_else() {
    assert_eq!(
        local_path("file:///tmp/an%20album.png"),
        Some(PathBuf::from("/tmp/an album.png"))
    );
    assert_eq!(local_path("file://localhost/a"), Some(PathBuf::from("/a")));
    for other in ["https://example.org/a.png", "file://host/a", "/a", ""] {
        assert_eq!(local_path(other), None, "{other}");
    }
    assert!(read_art(Path::new("/dev/zero")).is_none());
    let file = std::env::temp_dir().join(format!("openrecord-art-{}", std::process::id()));
    std::fs::write(&file, b"\xff\xd8\xffjpeg").unwrap();
    let url = format!("file://{}", file.display());
    let mut art = Art::default();
    assert_eq!(art.of(&url).as_deref(), Some(&b"\xff\xd8\xffjpeg"[..]));
    std::fs::remove_file(&file).unwrap();
    assert!(art.of(&url).is_some(), "read once");
    assert!(art.of("").is_none());
}
