//! The Upload and relay section of the Destinations page in a headless
//! window: what it says without the service, and its fields and buttons
//! saving the upload speed and the relay through the service Go Live
//! reads, off the UI thread, without ever showing the relay's key.

use std::sync::Arc;

use gpui::{
    px, size, Entity, EntityInputHandler, TestAppContext, VisualTestContext, WeakEntity, Window,
};
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryCredentialStore;
use openrecord_application::ports::destinations::{CredentialKey, CredentialStore, Secret};
use openrecord_application::ports::live::upload::{InMemoryUploadSettings, RELAY_CREDENTIAL};

use super::*;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::SettingsCategory;

/// A stand-in relay key, which nothing drawn or printed may quote.
const KEY: &str = "relay_0000_NEVER_SHOWN";
/// A stand-in relay URL, which no `Debug` may print.
const URL: &str = "rtmps://relay.example.invalid/live";

/// A credential store that refuses to store anything.
#[derive(Default)]
struct Refusing(InMemoryCredentialStore);

impl CredentialStore for Refusing {
    fn store(&self, _: CredentialKey, _: &Secret) -> Result<(), ApplicationError> {
        Err(ApplicationError::Adapter(
            "the keychain is locked".to_owned(),
        ))
    }

    fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
        self.0.load(key)
    }

    fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
        self.0.delete(key)
    }
}

/// In-memory services holding an upload service over `credentials`,
/// and that service.
fn services(credentials: Arc<dyn CredentialStore>) -> (UiServices, Arc<UploadService>) {
    let services = UiServices {
        credentials: Arc::clone(&credentials),
        ..UiServices::in_memory()
    }
    .with_destination_service();
    let upload = Arc::new(UploadService::new(
        Arc::new(InMemoryUploadSettings::default()),
        credentials,
        Arc::clone(&services.destination_service),
    ));
    (
        UiServices {
            upload: Some(Arc::clone(&upload)),
            ..services
        },
        upload,
    )
}

/// The Settings tab on its Destinations page over `services`, drawn and
/// with what it reads read.
fn open(services: UiServices) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(1600.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Destinations, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frame(&mut cx);
    frame(&mut cx);
    (view, cx)
}

/// Let the background executor run, draw, and let what the frame
/// started run too.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The speed, URL and key fields.
fn inputs(view: &Entity<SettingsView>, cx: &VisualTestContext) -> [Entity<TextInput>; 3] {
    view.read_with(cx, |view, _| {
        view.destinations
            .upload
            .inputs()
            .expect("the fields are made")
            .map(Entity::clone)
    })
}

/// Type `text` into `input` through the keyboard's input path.
fn type_into(cx: &mut VisualTestContext, input: &Entity<TextInput>, text: &str) {
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.replace_text_in_range(None, text, window, cx);
        });
    });
    frame(cx);
}

/// Focus `name`'s control and press Space, as the keyboard does.
fn press(view: &Entity<SettingsView>, cx: &mut VisualTestContext, name: &'static str) {
    let handle = view.update(cx, |view, cx| view.focus.get(name, 0, cx));
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.run_until_parked();
    let keystroke = gpui::Keystroke::parse("space").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    frame(cx);
    frame(cx);
}

fn notice(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Option<Notice> {
    view.read_with(cx, |view, _| view.destinations.upload.notice.clone())
}

#[test]
fn a_typed_speed_is_a_whole_number_of_kbps_in_range_or_nothing() {
    assert_eq!(parse_speed(""), Ok(None));
    assert_eq!(parse_speed("  "), Ok(None));
    assert_eq!(parse_speed(" 6000 "), Ok(Some(6000)));
    assert_eq!(parse_speed("1"), Ok(Some(1)));
    assert_eq!(
        parse_speed(&MAX_UPLOAD_KBPS.to_string()),
        Ok(Some(MAX_UPLOAD_KBPS))
    );
    for typed in ["6 000", "6.5", "-1", "6k", "+6"] {
        assert_eq!(
            parse_speed(typed),
            Err(Key::UploadSpeedNotANumber),
            "{typed}"
        );
    }
    for typed in ["0", "10000001", "99999999999999"] {
        assert_eq!(
            parse_speed(typed),
            Err(Key::UploadSpeedOutOfRange),
            "{typed}"
        );
    }
    assert_eq!(
        speed_problem(Key::UploadSpeedOutOfRange, Language::English),
        "Type a number from 1 to 10000000."
    );
}

#[test]
fn without_the_service_the_section_says_it_cannot_be_set() {
    let (_view, mut cx) = open(UiServices::in_memory().with_destination_service());
    assert!(cx.debug_bounds("upload-section").is_some());
    assert!(cx.debug_bounds("upload-unavailable").is_some());
}

#[test]
fn a_speed_typed_and_saved_is_what_go_live_reads() {
    let (services, upload) = services(Arc::new(InMemoryCredentialStore::default()));
    let (view, mut cx) = open(services);
    assert!(cx.debug_bounds("upload-section").is_some());
    assert!(cx.debug_bounds("upload-unavailable").is_none());
    let [speed, _, _] = inputs(&view, &cx);
    type_into(&mut cx, &speed, "8000");
    press(&view, &mut cx, "upload-speed-save");
    assert_eq!(upload.settings().expect("readable").upload_kbps, Some(8000));
    assert_eq!(notice(&view, &cx), Some(Notice::Saved));
    assert!(cx.debug_bounds("upload-saved").is_some());
    // The field is made again from what was saved.
    let [speed, _, _] = inputs(&view, &cx);
    assert_eq!(
        speed.read_with(&cx, |input, _| input.text().to_owned()),
        "8000"
    );

    // Emptied and saved: the speed is forgotten.
    cx.update(|window, cx| {
        speed.update(cx, |input, cx| {
            input.replace_text_in_range(Some(0..4), "", window, cx);
        });
    });
    frame(&mut cx);
    press(&view, &mut cx, "upload-speed-save");
    assert_eq!(upload.settings().expect("readable").upload_kbps, None);
}

#[test]
fn a_speed_out_of_range_cannot_be_saved() {
    let (services, upload) = services(Arc::new(InMemoryCredentialStore::default()));
    let (view, mut cx) = open(services);
    let [speed, _, _] = inputs(&view, &cx);
    type_into(&mut cx, &speed, "0");
    press(&view, &mut cx, "upload-speed-save");
    assert_eq!(upload.settings().expect("readable").upload_kbps, None);
    assert_eq!(notice(&view, &cx), None);
}

#[test]
fn a_relay_is_saved_off_turned_on_used_by_a_start_and_removed() {
    let credentials = Arc::new(InMemoryCredentialStore::default());
    let (services, upload) = services(Arc::clone(&credentials) as _);
    let (view, mut cx) = open(services);
    let [_, url, key] = inputs(&view, &cx);
    type_into(&mut cx, &url, URL);
    type_into(&mut cx, &key, KEY);
    press(&view, &mut cx, "upload-relay-save");

    let saved = upload.settings().expect("readable");
    let relay = saved.relay.expect("a relay is saved");
    assert_eq!(relay.url, URL);
    assert!(!relay.enabled, "a new relay is saved off");
    assert!(upload.has_relay_key().expect("readable"));
    assert_eq!(notice(&view, &cx), Some(Notice::Saved));
    // Nothing the section keeps prints the key or the URL.
    let printed = view.read_with(&cx, |view, _| format!("{:?}", view.destinations));
    assert!(
        !printed.contains(KEY) && !printed.contains(URL),
        "{printed}"
    );
    // The key left its field when it was saved.
    let [_, _, key] = inputs(&view, &cx);
    assert!(key.read_with(&cx, |input, _| input.with_secret(str::is_empty)));
    assert!(
        upload.resolve().expect("readable").is_none(),
        "off: Go Live sends to the channels"
    );

    // The switch puts it in force: a start sends to the relay with its key.
    press(&view, &mut cx, "upload-relay-switch");
    let target = upload
        .resolve()
        .expect("readable")
        .expect("the relay is on")
        .expect("the relay resolves");
    assert_eq!(target.server_url, URL);
    assert_eq!(
        target
            .stream_key
            .as_ref()
            .map(|key| key.expose().to_owned()),
        Some(KEY.to_owned())
    );

    // Removed: the relay and its key are forgotten.
    press(&view, &mut cx, "upload-relay-remove");
    assert_eq!(upload.settings().expect("readable").relay, None);
    assert_eq!(credentials.load(RELAY_CREDENTIAL).expect("readable"), None);
}

#[test]
fn a_relay_key_that_cannot_be_stored_is_said_without_the_key() {
    let (services, upload) = services(Arc::new(Refusing::default()));
    let (view, mut cx) = open(services);
    let [_, url, key] = inputs(&view, &cx);
    type_into(&mut cx, &url, URL);
    type_into(&mut cx, &key, KEY);
    press(&view, &mut cx, "upload-relay-save");
    let Some(Notice::NotSaved(reason)) = notice(&view, &cx) else {
        panic!("the save failed: {:?}", notice(&view, &cx));
    };
    let reason = reason.to_string();
    assert!(!reason.contains(KEY) && !reason.contains(URL), "{reason}");
    assert!(cx.debug_bounds("upload-not-saved").is_some());
    // The settings were put back: no relay without its key.
    assert_eq!(upload.settings().expect("readable").relay, None);
}

#[test]
fn a_linux_session_without_a_keyring_is_told_so_plainly() {
    let store = "secure credential storage is unavailable: no Secret Service, such as GNOME \
                 Keyring or KWallet, answers in this session";
    let reason = why(&RelayError::Storage(ApplicationError::Adapter(
        store.to_owned(),
    )));
    assert_eq!(reason.said_in(Language::English), store);
    let french = reason.said_in(Language::French);
    assert!(french.contains("ni GNOME Keyring ni KWallet"), "{french}");
    let refused = why(&RelayError::NoRelay);
    assert_ne!(refused.said_in(Language::French), refused.to_string());
}

#[test]
fn a_relay_url_that_is_not_rtmp_cannot_be_saved() {
    let (services, upload) = services(Arc::new(InMemoryCredentialStore::default()));
    let (view, mut cx) = open(services);
    let [_, url, _] = inputs(&view, &cx);
    type_into(&mut cx, &url, "https://relay.example.invalid/live");
    press(&view, &mut cx, "upload-relay-save");
    assert_eq!(upload.settings().expect("readable").relay, None);
    assert_eq!(notice(&view, &cx), None);
}

#[test]
fn leaving_the_page_wipes_a_typed_relay_key() {
    let (services, _upload) = services(Arc::new(InMemoryCredentialStore::default()));
    let (view, mut cx) = open(services);
    let [_, _, key] = inputs(&view, &cx);
    type_into(&mut cx, &key, KEY);
    assert!(!key.read_with(&cx, |input, _| input.with_secret(str::is_empty)));
    view.update(&mut cx, SettingsView::leave);
    assert!(key.read_with(&cx, |input, _| input.with_secret(str::is_empty)));
}
