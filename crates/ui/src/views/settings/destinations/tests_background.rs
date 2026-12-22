//! The Destinations page reads and writes off the UI thread (`TASK.md`
//! 11.7e): in a headless window over ports that record every call, no
//! call is made while a handler runs, only once the background executor
//! has run.
//!
//! GPUI's test dispatcher runs background tasks on the test thread, so a
//! thread identifier would prove nothing; what the tests check is that a
//! handler returns before any port is called, which is what keeps a slow
//! disk or a keychain prompt from freezing the window.

use std::sync::{Arc, Mutex};

use gpui::{
    px, size, Entity, EntityInputHandler, TestAppContext, VisualTestContext, WeakEntity, Window,
};
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, DestinationRepository, Secret,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{PlatformId, CUSTOM};
use openrecord_domain::stream::{Destination, Protocol};

use super::form::FormModel;
use super::Flow;
use crate::locale::Sentence;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

/// A stand-in key, which no message may quote.
const KEY: &str = "live_0000_NEVER_SHOWN";

/// Ports that record each call by name, and fail every save of a
/// destination when told to.
#[derive(Default)]
struct Recorder {
    calls: Mutex<Vec<&'static str>>,
    destinations: InMemoryDestinationRepository,
    credentials: InMemoryCredentialStore,
    fail_upsert: bool,
}

impl Recorder {
    fn log(&self, call: &'static str) {
        self.calls.lock().expect("the call log").push(call);
    }

    /// The calls made since the last time, which are forgotten.
    fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.calls.lock().expect("the call log"))
    }
}

impl DestinationRepository for Recorder {
    fn list(&self) -> Result<Vec<Destination>, ApplicationError> {
        self.log("list");
        self.destinations.list()
    }

    fn upsert(&self, destination: Destination) -> Result<(), ApplicationError> {
        self.log("upsert");
        if self.fail_upsert {
            return Err(ApplicationError::Adapter("disk full".to_owned()));
        }
        self.destinations.upsert(destination)
    }

    fn remove(&self, id: DestinationId) -> Result<(), ApplicationError> {
        self.log("remove");
        self.destinations.remove(id)
    }
}

impl CredentialStore for Recorder {
    fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
        self.log("store");
        self.credentials.store(key, secret)
    }

    fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
        self.log("load");
        self.credentials.load(key)
    }

    fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
        self.log("delete");
        self.credentials.delete(key)
    }
}

fn sample(id: u64) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::custom(),
        channel: "Sample studio feed".to_owned(),
        protocol: Protocol::Rtmps,
        ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
        enabled: true,
    }
}

/// The Settings tab on its Destinations page, over `recorder`, drawn once
/// and with the list read.
fn open(recorder: &Arc<Recorder>) -> (VisualTestContext, Entity<SettingsView>) {
    let mut app = TestAppContext::single();
    app.set_global(
        UiServices {
            destinations: Arc::clone(recorder) as Arc<dyn DestinationRepository>,
            credentials: Arc::clone(recorder) as Arc<dyn CredentialStore>,
            ..UiServices::in_memory()
        }
        .with_destination_service(),
    );
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(800.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Destinations, cx);
        view
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frame(&mut cx);
    (cx, view)
}

/// Let the background executor run, then draw a frame and let what the
/// frame started run too.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

fn listed(cx: &VisualTestContext, view: &Entity<SettingsView>) -> Vec<Destination> {
    view.read_with(cx, |view, _| view.destinations.listed().to_vec())
}

fn form_open(cx: &VisualTestContext, view: &Entity<SettingsView>) -> bool {
    view.read_with(cx, |view, _| {
        matches!(view.destinations.flow, Flow::Form(_))
    })
}

/// Open the add form for a custom RTMPS server with valid fields, and
/// type `key` into its key field through the keyboard's input path.
fn fill_add_form(cx: &mut VisualTestContext, view: &Entity<SettingsView>, key: &str) {
    view.update(cx, |view, cx| {
        view.open_form(
            FormModel::add(&CUSTOM),
            "Sample backup",
            "rtmps://backup.example.invalid/app",
            cx,
        );
        view.set_form_protocol(Protocol::Rtmps, cx);
    });
    let input = view.read_with(cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => form.key.clone(),
        _ => panic!("the form is open"),
    });
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            input.replace_text_in_range(None, key, window, cx);
        });
    });
}

#[test]
fn the_page_calls_no_port_while_a_handler_runs() {
    let recorder = Arc::new(Recorder::default());
    recorder.destinations.upsert(sample(1)).unwrap();
    let id = DestinationId::from_raw(1);
    let (mut cx, view) = open(&recorder);
    assert_eq!(listed(&cx, &view).len(), 1);
    assert!(recorder.take().contains(&"list"));

    // The switch moves at once; the write waits for the executor.
    view.update(&mut cx, |view, cx| view.toggle_destination(id, cx));
    assert_eq!(recorder.take(), Vec::<&str>::new());
    assert!(!listed(&cx, &view)[0].enabled);
    frame(&mut cx);
    assert!(recorder.take().contains(&"upsert"));
    assert!(!recorder.destinations.list().unwrap()[0].enabled);
    assert!(!listed(&cx, &view)[0].enabled);

    // Edit opens its form once the key check has run.
    view.update(&mut cx, |view, cx| view.open_edit(id, cx));
    assert_eq!(recorder.take(), Vec::<&str>::new());
    assert!(!form_open(&cx, &view));
    frame(&mut cx);
    assert!(recorder.take().contains(&"load"));
    assert!(form_open(&cx, &view));

    // Save, pressed twice before the first ends, writes once.
    view.update(&mut cx, |view, cx| {
        view.save_form(cx);
        view.save_form(cx);
    });
    assert_eq!(recorder.take(), Vec::<&str>::new());
    let saving = view.read_with(&cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => form.saving,
        _ => false,
    });
    assert!(saving);
    frame(&mut cx);
    let calls = recorder.take();
    assert_eq!(
        calls.iter().filter(|call| **call == "upsert").count(),
        1,
        "{calls:?}"
    );
    assert!(!form_open(&cx, &view));
    // The edit kept the switch as it was stored: off.
    assert!(!recorder.destinations.list().unwrap()[0].enabled);

    // Removal: the row goes at once, the secrets and the destination once
    // the executor runs.
    view.update(&mut cx, |view, cx| view.remove_destination(id, cx));
    assert_eq!(recorder.take(), Vec::<&str>::new());
    assert_eq!(listed(&cx, &view), Vec::<Destination>::new());
    frame(&mut cx);
    let calls = recorder.take();
    assert!(
        calls.ends_with(&["delete", "delete", "remove", "list"]),
        "{calls:?}"
    );
    assert_eq!(
        recorder.destinations.list().unwrap(),
        Vec::<Destination>::new()
    );
    assert_eq!(listed(&cx, &view), Vec::<Destination>::new());
}

#[test]
fn an_added_destination_is_saved_with_its_key_off_the_ui_thread() {
    let recorder = Arc::new(Recorder::default());
    let (mut cx, view) = open(&recorder);
    assert_eq!(listed(&cx, &view), Vec::<Destination>::new());
    fill_add_form(&mut cx, &view, KEY);
    recorder.take();

    view.update(&mut cx, SettingsView::save_form);
    assert_eq!(recorder.take(), Vec::<&str>::new());
    frame(&mut cx);
    assert!(recorder.take().contains(&"store"));
    assert!(!form_open(&cx, &view));
    let shown = listed(&cx, &view);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].channel, "Sample backup");
    let saved = recorder.credentials.load(CredentialKey {
        destination: shown[0].id,
        kind: CredentialKind::StreamKey,
    });
    assert_eq!(saved.unwrap().unwrap().expose(), KEY);
}

#[test]
fn a_failed_save_keeps_the_form_open_and_never_quotes_the_key() {
    let recorder = Arc::new(Recorder {
        fail_upsert: true,
        ..Recorder::default()
    });
    let (mut cx, view) = open(&recorder);
    fill_add_form(&mut cx, &view, KEY);
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);

    let (error, saving, cleared) = view.read_with(&cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => (
            form.model.save_error.as_ref().map(Sentence::said),
            form.saving,
            form.model.key_cleared,
        ),
        _ => panic!("the form stays open"),
    });
    let error = error.expect("the reason is shown");
    assert!(
        error.starts_with("Could not save this destination: "),
        "{error}"
    );
    assert!(!error.contains(KEY), "{error}");
    assert!(!saving);
    // The key was moved out of its field for the save: it must be typed
    // again.
    assert!(cleared);
    assert_eq!(
        recorder.destinations.list().unwrap(),
        Vec::<Destination>::new()
    );
}

#[test]
fn a_save_that_fails_after_its_form_closed_is_said_above_the_list() {
    let recorder = Arc::new(Recorder {
        fail_upsert: true,
        ..Recorder::default()
    });
    let (mut cx, view) = open(&recorder);
    fill_add_form(&mut cx, &view, KEY);
    view.update(&mut cx, |view, cx| {
        view.save_form(cx);
        view.close_destination_flow(cx);
    });
    frame(&mut cx);

    let notice = view.read_with(&cx, |view, _| {
        view.destinations.notice.as_ref().map(Sentence::said)
    });
    let notice = notice.expect("the failure is said");
    assert!(
        notice.starts_with("Could not save this destination: "),
        "{notice}"
    );
    assert!(!notice.contains(KEY), "{notice}");
    assert!(!form_open(&cx, &view));
}

#[test]
fn a_destination_whose_platform_left_the_catalog_cannot_be_saved_from_the_form() {
    let recorder = Arc::new(Recorder::default());
    let retired = Destination {
        platform: PlatformId::new("sample-retired-platform"),
        ..sample(1)
    };
    recorder.destinations.upsert(retired.clone()).unwrap();
    recorder
        .credentials
        .store(
            CredentialKey {
                destination: retired.id,
                kind: CredentialKind::StreamKey,
            },
            &Secret::new(KEY),
        )
        .unwrap();
    let (mut cx, view) = open(&recorder);
    view.update(&mut cx, |view, cx| view.open_edit(retired.id, cx));
    frame(&mut cx);
    assert!(form_open(&cx, &view));
    recorder.take();

    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);

    let error = view.read_with(&cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => form.model.save_error.as_ref().map(Sentence::said),
        _ => panic!("the form stays open"),
    });
    assert_eq!(
        error.as_deref(),
        Some("Could not save this destination: the platform is not in the catalog.")
    );
    // The service refused before writing anything.
    assert!(!recorder.take().contains(&"upsert"));
    assert_eq!(recorder.destinations.list().unwrap(), vec![retired]);
}

/// What a stream started now would publish to: every enabled
/// destination's URL and key, read by the shared service under its lock.
fn stream_targets(cx: &mut VisualTestContext) -> Vec<(DestinationId, String, Option<String>)> {
    let service = cx.update(|_, cx| Arc::clone(&cx.global::<UiServices>().destination_service));
    service
        .resolve_enabled()
        .expect("the destinations are read")
        .into_iter()
        .map(|(id, target)| {
            let target = target.expect("the destination resolves");
            assert_eq!(target.destination, id);
            let key = target
                .stream_key
                .as_ref()
                .map(|key| key.expose().to_owned());
            (id, target.server_url, key)
        })
        .collect()
}

/// Replace the whole text of a form field through the keyboard's input
/// path.
fn retype(
    cx: &mut VisualTestContext,
    view: &Entity<SettingsView>,
    field: impl Fn(&super::Form) -> Entity<crate::components::TextInput>,
    text: &str,
) {
    let input = view.read_with(cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => field(form),
        _ => panic!("the form is open"),
    });
    cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            let length = input.text().encode_utf16().count();
            input.replace_text_in_range(Some(0..length), text, window, cx);
        });
    });
}

#[test]
fn add_edit_and_remove_reach_the_stream_start_through_the_service() {
    const NEW_KEY: &str = "live_1111_NEVER_SHOWN";
    let recorder = Arc::new(Recorder::default());
    let (mut cx, view) = open(&recorder);
    assert_eq!(stream_targets(&mut cx), []);

    // Add: the key is stored with the destination, and a stream started
    // now would publish to the typed server with the typed key.
    fill_add_form(&mut cx, &view, KEY);
    recorder.take();
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    let calls = recorder.take();
    let store = calls.iter().position(|call| *call == "store");
    let upsert = calls.iter().position(|call| *call == "upsert");
    assert!(store.is_some() && store < upsert, "{calls:?}");
    let id = listed(&cx, &view)[0].id;
    assert_eq!(
        stream_targets(&mut cx),
        [(
            id,
            "rtmps://backup.example.invalid/app".to_owned(),
            Some(KEY.to_owned())
        )]
    );

    // Edit: a new server and a new key replace the old ones.
    view.update(&mut cx, |view, cx| view.open_edit(id, cx));
    frame(&mut cx);
    retype(
        &mut cx,
        &view,
        |form| form.url.clone(),
        "rtmps://edited.example.invalid/live2",
    );
    retype(&mut cx, &view, |form| form.key.clone(), NEW_KEY);
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    assert!(!form_open(&cx, &view));
    assert_eq!(
        stream_targets(&mut cx),
        [(
            id,
            "rtmps://edited.example.invalid/live2".to_owned(),
            Some(NEW_KEY.to_owned())
        )]
    );

    // Switched off: no longer part of a stream, key kept.
    view.update(&mut cx, |view, cx| view.toggle_destination(id, cx));
    frame(&mut cx);
    assert_eq!(stream_targets(&mut cx), []);
    let stream_key = CredentialKey {
        destination: id,
        kind: CredentialKind::StreamKey,
    };
    assert_eq!(
        recorder
            .credentials
            .load(stream_key)
            .unwrap()
            .map(|key| key.expose().to_owned()),
        Some(NEW_KEY.to_owned())
    );

    // Remove: the secret goes before the destination.
    recorder.take();
    view.update(&mut cx, |view, cx| view.remove_destination(id, cx));
    frame(&mut cx);
    let calls = recorder.take();
    let delete = calls.iter().position(|call| *call == "delete");
    let remove = calls.iter().position(|call| *call == "remove");
    assert!(delete.is_some() && delete < remove, "{calls:?}");
    assert_eq!(recorder.credentials.load(stream_key).unwrap(), None);
    assert_eq!(
        recorder.destinations.list().unwrap(),
        Vec::<Destination>::new()
    );
    assert_eq!(stream_targets(&mut cx), []);
}

#[test]
fn a_failed_add_takes_its_stored_key_back() {
    let recorder = Arc::new(Recorder {
        fail_upsert: true,
        ..Recorder::default()
    });
    let (mut cx, view) = open(&recorder);
    fill_add_form(&mut cx, &view, KEY);
    recorder.take();
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);

    let calls = recorder.take();
    let writes: Vec<&str> = calls
        .iter()
        .copied()
        .filter(|call| matches!(*call, "store" | "upsert"))
        .collect();
    assert_eq!(writes, ["store", "upsert"], "{calls:?}");
    let upsert = calls.iter().position(|call| *call == "upsert").unwrap();
    assert_eq!(calls.get(upsert + 1), Some(&"delete"), "{calls:?}");
    // Identifiers start at 1: the key the add stored there is gone.
    let stream_key = CredentialKey {
        destination: DestinationId::from_raw(1),
        kind: CredentialKind::StreamKey,
    };
    assert_eq!(recorder.credentials.load(stream_key).unwrap(), None);
    assert!(form_open(&cx, &view));
    assert_eq!(stream_targets(&mut cx), []);
}

/// A stand-in SRT passphrase, which no message may quote.
const PASSPHRASE: &str = "srt_pass_NEVER_SHOWN";

fn saved_passphrase(recorder: &Recorder, id: DestinationId) -> Option<String> {
    recorder
        .credentials
        .load(CredentialKey {
            destination: id,
            kind: CredentialKind::SrtPassphrase,
        })
        .unwrap()
        .map(|secret| secret.expose().to_owned())
}

#[test]
fn an_srt_passphrase_is_saved_kept_on_edit_and_dropped_when_srt_is_left() {
    let recorder = Arc::new(Recorder::default());
    let (mut cx, view) = open(&recorder);
    view.update(&mut cx, |view, cx| {
        view.open_form(
            FormModel::add(&CUSTOM),
            "Sample SRT feed",
            "srt://srt.example.invalid:9000",
            cx,
        );
        view.set_form_protocol(Protocol::Srt, cx);
    });
    retype(&mut cx, &view, |form| form.key.clone(), KEY);
    retype(&mut cx, &view, |form| form.passphrase.clone(), PASSPHRASE);
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    assert!(!form_open(&cx, &view));
    let id = listed(&cx, &view)[0].id;
    assert_eq!(saved_passphrase(&recorder, id).as_deref(), Some(PASSPHRASE));
    // What a stream start reads for this destination.
    let service = cx.update(|_, cx| Arc::clone(&cx.global::<UiServices>().destination_service));
    let targets = service.resolve_enabled().unwrap();
    let target = targets[0].1.as_ref().unwrap();
    assert_eq!(
        target.srt_passphrase.as_ref().map(Secret::expose),
        Some(PASSPHRASE)
    );

    // Edited with the field left empty: the saved passphrase stays, and
    // the form says so.
    view.update(&mut cx, |view, cx| view.open_edit(id, cx));
    frame(&mut cx);
    let saved = view.read_with(&cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => form.model.passphrase.saved,
        _ => panic!("the form is open"),
    });
    assert!(saved);
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    assert!(!form_open(&cx, &view));
    assert_eq!(saved_passphrase(&recorder, id).as_deref(), Some(PASSPHRASE));

    // Moved to RTMPS: the passphrase has no use any more and is deleted.
    view.update(&mut cx, |view, cx| view.open_edit(id, cx));
    frame(&mut cx);
    view.update(&mut cx, |view, cx| {
        view.set_form_protocol(Protocol::Rtmps, cx);
    });
    retype(
        &mut cx,
        &view,
        |form| form.url.clone(),
        "rtmps://live.example.invalid/app",
    );
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    assert!(!form_open(&cx, &view));
    assert_eq!(saved_passphrase(&recorder, id), None);
}

#[test]
fn an_srt_latency_is_saved_with_the_address_and_shown_in_its_field() {
    let recorder = Arc::new(Recorder::default());
    let (mut cx, view) = open(&recorder);
    view.update(&mut cx, |view, cx| {
        view.open_form(
            FormModel::add(&CUSTOM),
            "Sample SRT feed",
            "srt://srt.example.invalid:9000",
            cx,
        );
        view.set_form_protocol(Protocol::Srt, cx);
    });
    // In microseconds, as other programs write it: refused, not saved.
    retype(&mut cx, &view, |form| form.latency.input.clone(), "200000");
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    let error = view.read_with(&cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => form.latency.error.clone(),
        _ => panic!("the form is open"),
    });
    assert!(error.is_some_and(|error| error.contains("8000")));

    retype(&mut cx, &view, |form| form.latency.input.clone(), "250");
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    assert!(!form_open(&cx, &view));
    let saved = |cx: &gpui::VisualTestContext| listed(cx, &view)[0].clone();
    let destination = saved(&cx);
    assert_eq!(
        destination.ingest_url.as_deref(),
        Some("srt://srt.example.invalid:9000?latency=250")
    );

    // On an edit each is back in its own field, and an empty latency
    // takes it out of the address.
    view.update(&mut cx, |view, cx| view.open_edit(destination.id, cx));
    frame(&mut cx);
    let texts = view.read_with(&cx, |view, cx| match &view.destinations.flow {
        Flow::Form(form) => {
            [&form.url, &form.latency.input].map(|input| input.read(cx).text().to_owned())
        }
        _ => panic!("the form is open"),
    });
    assert_eq!(texts, ["srt://srt.example.invalid:9000", "250"]);
    retype(&mut cx, &view, |form| form.latency.input.clone(), "");
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    assert_eq!(
        saved(&cx).ingest_url.as_deref(),
        Some("srt://srt.example.invalid:9000")
    );
}

#[test]
fn a_saved_srt_passphrase_can_be_removed_from_the_form() {
    let recorder = Arc::new(Recorder::default());
    let (mut cx, view) = open(&recorder);
    view.update(&mut cx, |view, cx| {
        view.open_form(
            FormModel::add(&CUSTOM),
            "Sample SRT feed",
            "srt://srt.example.invalid:9000",
            cx,
        );
        view.set_form_protocol(Protocol::Srt, cx);
    });
    retype(&mut cx, &view, |form| form.key.clone(), KEY);
    retype(&mut cx, &view, |form| form.passphrase.clone(), PASSPHRASE);
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    let id = listed(&cx, &view)[0].id;
    assert_eq!(saved_passphrase(&recorder, id).as_deref(), Some(PASSPHRASE));

    // Edited, removal asked for, the field left empty.
    view.update(&mut cx, |view, cx| view.open_edit(id, cx));
    frame(&mut cx);
    view.update(&mut cx, |view, cx| {
        let Flow::Form(form) = &mut view.destinations.flow else {
            panic!("the form is open");
        };
        assert!(form.model.passphrase_removable());
        form.model.passphrase.remove = true;
        cx.notify();
    });
    view.update(&mut cx, SettingsView::save_form);
    frame(&mut cx);
    assert!(!form_open(&cx, &view));
    assert_eq!(saved_passphrase(&recorder, id), None);
    // The key stays, and a stream start reads no passphrase.
    let service = cx.update(|_, cx| Arc::clone(&cx.global::<UiServices>().destination_service));
    let targets = service.resolve_enabled().unwrap();
    let target = targets[0].1.as_ref().unwrap();
    assert!(target.srt_passphrase.is_none());
    assert!(service.has_stream_key(id).unwrap());

    // Opened again: nothing saved, so nothing to remove.
    view.update(&mut cx, |view, cx| view.open_edit(id, cx));
    frame(&mut cx);
    let removable = view.read_with(&cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => form.model.passphrase_removable(),
        _ => panic!("the form is open"),
    });
    assert!(!removable);
}
