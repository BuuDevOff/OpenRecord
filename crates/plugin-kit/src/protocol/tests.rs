use std::io::Cursor;

use super::settings::OnAir;
use super::*;

fn framed(body: &[u8]) -> Vec<u8> {
    let mut bytes = u32::try_from(body.len()).unwrap().to_le_bytes().to_vec();
    bytes.extend_from_slice(body);
    bytes
}

fn read_plugin(bytes: &[u8]) -> Result<Option<PluginMessage>, ProtocolError> {
    read_frame(&mut Cursor::new(bytes))
}

fn read_host(bytes: &[u8]) -> Result<Option<HostMessage>, ProtocolError> {
    read_frame(&mut Cursor::new(bytes))
}

#[test]
#[allow(clippy::too_many_lines)]
fn every_message_survives_a_round_trip() {
    let host = [
        HostMessage::Hello {
            protocol: PROTOCOL_VERSION,
            host_api: "0.1.0".into(),
            plugin_id: "org.example.tone".into(),
            granted: vec!["notify".into(), "storage".into()],
        },
        HostMessage::Ping { seq: 7 },
        HostMessage::Reply {
            id: 3,
            outcome: Outcome::Done,
        },
        HostMessage::Reply {
            id: 4,
            outcome: Outcome::Refused(Refusal::OverQuota),
        },
        HostMessage::Shutdown {},
        HostMessage::DrawFrame {
            seq: 1,
            time_us: 5,
            picture: None,
        },
        HostMessage::StreamStart {
            video: StreamVideo {
                codec: "h264".into(),
                width: 1920,
                height: 1080,
                fps_num: 60,
                fps_den: 1,
                framing: "annex-b".into(),
                config: "0164".into(),
            },
            audio: vec![StreamAudio {
                codec: "aac".into(),
                sample_rate: 48_000,
                channels: 2,
                config: "1190".into(),
            }],
        },
        HostMessage::StreamEnd {},
        HostMessage::PictureSettings {
            picture: 2,
            settings: [("platform".into(), "twitch".into())].into(),
        },
        HostMessage::EndPicture { picture: 2 },
        HostMessage::EndAudio { instance: 4 },
        HostMessage::EndFilter { instance: 5 },
        HostMessage::Viewers {
            platforms: vec![Audience {
                platform: "twitch".into(),
                state: OnAir::Live,
                viewers: Some(12),
            }],
        },
    ];
    let label = || settings::Label::from([("en".into(), "Logo".into())]);
    let plugin = [
        PluginMessage::Welcome {
            protocol: PROTOCOL_VERSION,
            plugin_id: "org.example.tone".into(),
            plugin_version: "1.0.0".into(),
        },
        PluginMessage::Pong { seq: 7 },
        PluginMessage::Request {
            id: 1,
            call: Call::Notify { text: "hi".into() },
        },
        PluginMessage::Request {
            id: 2,
            call: Call::Store {
                key: "a.b".into(),
                value: "c".into(),
            },
        },
        PluginMessage::Log {
            text: "line".into(),
        },
        PluginMessage::Goodbye {},
        PluginMessage::Request {
            id: 3,
            call: Call::ShowText { text: "a".into() },
        },
        PluginMessage::NoFrame { seq: 1 },
        PluginMessage::Request {
            id: 4,
            call: Call::OfferSettings {
                settings: vec![
                    Setting::Choice {
                        key: "platform".into(),
                        label: label(),
                        options: vec![settings::Choice {
                            value: "all".into(),
                            label: label(),
                        }],
                        default: "all".into(),
                    },
                    Setting::Toggle {
                        key: "name".into(),
                        label: label(),
                        default: true,
                    },
                    Setting::Picture {
                        key: "logo".into(),
                        label: label(),
                    },
                ],
            },
        },
    ];
    let mut bytes = Vec::new();
    for message in &host {
        write_frame(&mut bytes, message).unwrap();
    }
    let mut cursor = Cursor::new(bytes);
    for message in &host {
        assert_eq!(
            read_frame::<_, HostMessage>(&mut cursor).unwrap().as_ref(),
            Some(message)
        );
    }
    assert_eq!(read_frame::<_, HostMessage>(&mut cursor), Ok(None));

    let mut bytes = Vec::new();
    for message in &plugin {
        write_frame(&mut bytes, message).unwrap();
    }
    let mut cursor = Cursor::new(bytes);
    for message in &plugin {
        assert_eq!(
            read_frame::<_, PluginMessage>(&mut cursor)
                .unwrap()
                .as_ref(),
            Some(message)
        );
    }
    assert_eq!(read_frame::<_, PluginMessage>(&mut cursor), Ok(None));
}

#[test]
fn the_wire_form_is_the_documented_one() {
    let mut bytes = Vec::new();
    write_frame(
        &mut bytes,
        &PluginMessage::Request {
            id: 1,
            call: Call::Notify { text: "hi".into() },
        },
    )
    .unwrap();
    let body = br#"{"type":"request","id":1,"call":{"op":"notify","text":"hi"}}"#;
    assert_eq!(bytes, framed(body));

    let mut bytes = Vec::new();
    write_frame(
        &mut bytes,
        &HostMessage::Reply {
            id: 1,
            outcome: Outcome::Refused(Refusal::NotGranted),
        },
    )
    .unwrap();
    let body = br#"{"type":"reply","id":1,"outcome":{"refused":"not-granted"}}"#;
    assert_eq!(bytes, framed(body));

    assert_eq!(
        read_host(&framed(br#"{"type":"shutdown"}"#)),
        Ok(Some(HostMessage::Shutdown {}))
    );
}

#[test]
fn frames_with_a_bad_length_are_refused_before_the_body_is_read() {
    assert_eq!(read_plugin(&[]), Ok(None));
    assert_eq!(read_plugin(&[1, 0]), Err(ProtocolError::Truncated));
    assert_eq!(read_plugin(&[0, 0, 0, 0]), Err(ProtocolError::Empty));
    let too_large = u32::try_from(MAX_FRAME_BYTES + 1).unwrap();
    assert_eq!(
        read_plugin(&too_large.to_le_bytes()),
        Err(ProtocolError::TooLarge(too_large))
    );
    assert_eq!(
        read_plugin(&u32::MAX.to_le_bytes()),
        Err(ProtocolError::TooLarge(u32::MAX))
    );
    let mut cut = framed(br#"{"type":"goodbye"}"#);
    cut.pop();
    assert_eq!(read_plugin(&cut), Err(ProtocolError::Truncated));
}

#[test]
fn a_frame_of_exactly_the_cap_is_read() {
    let filler = "x".repeat(MAX_FRAME_BYTES - r#"{"type":"log","text":""}"#.len());
    let body = format!(r#"{{"type":"log","text":"{filler}"}}"#);
    assert_eq!(body.len(), MAX_FRAME_BYTES);
    assert_eq!(
        read_plugin(&framed(body.as_bytes())),
        Ok(Some(PluginMessage::Log { text: filler }))
    );
}

#[test]
fn a_message_too_large_is_not_written() {
    let text = "x".repeat(MAX_FRAME_BYTES);
    let mut bytes = Vec::new();
    assert!(matches!(
        write_frame(&mut bytes, &PluginMessage::Log { text }),
        Err(ProtocolError::TooLarge(_))
    ));
    assert_eq!(bytes, Vec::<u8>::new());
}

#[test]
fn bodies_outside_protocol_one_are_refused() {
    let refused: &[&[u8]] = &[
        b"not json",
        b"\xEF\xBB\xBF{\"type\":\"goodbye\"}",
        b"[]",
        b"{}",
        br#"{"type":"unknown"}"#,
        br#"{"type":"ping","seq":1}"#,
        br#"{"type":"goodbye","extra":1}"#,
        br#"{"type":"pong"}"#,
        br#"{"type":"pong","seq":-1}"#,
        br#"{"type":"pong","seq":1.5}"#,
        br#"{"type":"pong","seq":"1"}"#,
        br#"{"type":"pong","seq":1,"seq":2}"#,
        br#"{"type":"pong","seq":1} {}"#,
        br#"{"type":"request","id":1,"call":{"op":"delete"}}"#,
        br#"{"type":"request","id":1,"call":{"op":"notify","text":"a","x":1}}"#,
        br#"{"type":"welcome","protocol":1,"plugin_id":"a.b"}"#,
        b"\xFF\xFE",
        br#"["goodbye"]"#,
        br#"["pong",1]"#,
        br#"["request",1,["notify","hi"]]"#,
        br#"["welcome",1,"org.openrecord.example","1.0.0"]"#,
        br#"{"type":"request","id":1,"call":["notify","hi"]}"#,
        br#"{"type":"welcome","protocol":1,"plugin_id":["a"],"plugin_version":"1.0.0"}"#,
    ];
    for body in refused {
        assert_eq!(
            read_plugin(&framed(body)),
            Err(ProtocolError::Malformed),
            "{}",
            String::from_utf8_lossy(body)
        );
    }
}

#[test]
fn a_host_hello_with_its_granted_list_is_read() {
    let body = br#"{"type":"hello","protocol":1,"host_api":"0.1.0","plugin_id":"a.b","granted":["notify"]}"#;
    assert!(matches!(
        read_host(&framed(body)),
        Ok(Some(HostMessage::Hello { .. }))
    ));
    let bad =
        br#"{"type":"hello","protocol":1,"host_api":"0.1.0","plugin_id":"a.b","granted":[1]}"#;
    assert_eq!(read_host(&framed(bad)), Err(ProtocolError::Malformed));
}

#[test]
fn errors_never_repeat_the_frame() {
    let marker = "secret-marker-in-a-frame";
    let body = format!(r#"{{"type":"{marker}"}}"#);
    let error = read_plugin(&framed(body.as_bytes())).unwrap_err();
    assert!(!error.to_string().contains(marker));
    assert!(!format!("{error:?}").contains(marker));
}

#[test]
fn calls_keep_the_field_rules() {
    let notify = |text: &str| Call::Notify { text: text.into() };
    let store = |key: &str| Call::Store {
        key: key.into(),
        value: String::new(),
    };
    assert!(notify("Scene changed").is_well_formed());
    assert!(notify(&"é".repeat(MAX_TEXT_CHARS)).is_well_formed());
    assert!(!notify("").is_well_formed());
    assert!(!notify(&"a".repeat(MAX_TEXT_CHARS + 1)).is_well_formed());
    assert!(!notify("two\nlines").is_well_formed());
    assert!(store("counter.v1_a-b").is_well_formed());
    assert!(store(&"k".repeat(MAX_KEY_BYTES)).is_well_formed());
    assert!(!store("").is_well_formed());
    assert!(!store(&"k".repeat(MAX_KEY_BYTES + 1)).is_well_formed());
    assert!(!store("Upper").is_well_formed());
    assert!(!store("../escape").is_well_formed());
    assert!(!store("a/b").is_well_formed());
    assert!(!store("..").is_well_formed());
    assert!(!store(".hidden").is_well_formed());
    assert!(!store("-flag").is_well_formed());
    assert!(!store("nul").is_well_formed());
    assert!(!store("aux").is_well_formed());
    assert!(!store("con.json").is_well_formed());
    assert!(!store("com1.txt").is_well_formed());
    assert!(!store("lpt9").is_well_formed());
    assert!(!store("name.").is_well_formed());
    assert!(store("console").is_well_formed());
}

#[test]
fn a_media_message_is_followed_by_its_raw_bytes() {
    let message = PluginMessage::VideoFrame {
        seq: 3,
        width: 1,
        height: 1,
        bytes: 4,
    };
    let mut bytes = Vec::new();
    write_frame_with(&mut bytes, &message, &[1, 2, 3, 4]).unwrap();
    write_frame(&mut bytes, &PluginMessage::Pong { seq: 9 }).unwrap();
    let body = br#"{"type":"video-frame","seq":3,"width":1,"height":1,"bytes":4}"#;
    let mut expected = framed(body);
    expected.extend_from_slice(&[1, 2, 3, 4]);
    assert_eq!(bytes[..expected.len()], expected);

    let mut input = Cursor::new(bytes);
    assert_eq!(read_frame(&mut input), Ok(Some(message)));
    assert_eq!(media::read_payload(&mut input, 4), Ok(vec![1, 2, 3, 4]));
    assert_eq!(
        read_frame(&mut input),
        Ok(Some(PluginMessage::Pong { seq: 9 }))
    );
}

#[test]
fn the_host_never_announces_bytes_beyond_a_limit() {
    let packet = |bytes| HostMessage::Packet {
        audio_track: None,
        pts_us: 0,
        dts_us: 0,
        keyframe: true,
        bytes,
    };
    assert_eq!(packet(1).payload_bytes(), Some(1));
    assert_eq!(packet(0).payload_bytes(), None);
    assert_eq!(packet(media::MAX_PACKET_BYTES + 1).payload_bytes(), None);
    let block = |channels, bytes| HostMessage::ProcessAudio {
        seq: 1,
        sample_rate: 48_000,
        channels,
        instance: None,
        bytes,
    };
    assert_eq!(block(2, 8).payload_bytes(), Some(8));
    assert_eq!(block(2, 4).payload_bytes(), None);
    assert_eq!(HostMessage::Shutdown {}.payload_bytes(), Some(0));
}

#[test]
fn only_the_audio_tracks_of_a_stream_are_a_list_of_objects() {
    let video = r#"{"codec":"h264","width":2,"height":2,"fps_num":1,"fps_den":1,"framing":"annex-b","config":""}"#;
    let start = |audio: &str| {
        read_host(&framed(
            format!(r#"{{"type":"stream-start","video":{video},"audio":{audio}}}"#).as_bytes(),
        ))
    };
    assert!(start("[]").unwrap().is_some());
    assert!(
        start(r#"[{"codec":"aac","sample_rate":48000,"channels":2,"config":""}]"#)
            .unwrap()
            .is_some()
    );
    // A track written as an array of its fields is no track.
    assert_eq!(
        start(r#"[["aac",48000,2,""]]"#),
        Err(ProtocolError::Malformed)
    );
}

#[test]
fn a_widget_shows_lines_but_no_other_control_character() {
    let show = |text: &str| Call::ShowText { text: text.into() }.is_well_formed();
    assert!(show(""));
    assert!(show("Goal\n12 of 50"));
    assert!(show(&"é".repeat(MAX_WIDGET_CHARS)));
    assert!(!show(&"é".repeat(MAX_WIDGET_CHARS + 1)));
    assert!(!show("a\tb"));
    assert!(!show("a\u{1b}[0m"));
}

#[test]
fn the_messages_of_host_api_0_1_4_come_back_as_they_went() {
    let label = || settings::Label::from([("en".to_owned(), "A".to_owned())]);
    let told = [
        HostMessage::Spectrum {
            listener: 1,
            time_us: 5,
            peak: vec![1, 2],
            rms: vec![3, 4],
            bands: vec![0, 65535],
            wave: vec![32768],
        },
        HostMessage::Inputs {
            time_us: 5,
            events: vec![
                Input::Key {
                    code: "KeyA".into(),
                    down: true,
                },
                Input::Move { dx: -1, dy: 2 },
            ],
        },
        HostMessage::Scenes {
            active: Some("Game".into()),
            names: vec!["Game".into()],
        },
    ];
    for message in told {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &message).unwrap();
        let back: HostMessage = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
        assert_eq!(back, message);
    }
    let number = settings::Setting::Number {
        key: "size".into(),
        label: label(),
        min: 0.0,
        max: 1.0,
        step: 0.1,
        default: 0.5,
        only_when: Some(("on".into(), "true".into())),
    };
    let on = settings::Setting::Toggle {
        key: "on".into(),
        label: label(),
        default: true,
    };
    let offer = |settings| Call::OfferSettings { settings };
    assert!(offer(vec![on.clone(), number.clone()]).is_well_formed());
    assert!(
        !offer(vec![number.clone(), on]).is_well_formed(),
        "not before it"
    );
    let asked = PluginMessage::Request {
        id: 1,
        call: offer(vec![number]),
    };
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &asked).unwrap();
    let back: PluginMessage = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
    assert_eq!(back, asked);
}
