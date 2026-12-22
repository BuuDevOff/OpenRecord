//! The Title section: its checks, its lines, and what it saves in a
//! headless window over in-memory ports.

use std::sync::Arc;

use gpui::{px, size, Entity, EntityInputHandler, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use openrecord_application::ports::destinations::{CredentialStore, DestinationRepository};
use openrecord_domain::platform::{self, PlatformId, PlatformInfo, CUSTOM};
use openrecord_domain::stream::metadata::StreamMetadata;

use super::super::form::FormModel;
use super::super::Flow;
use super::*;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::SettingsCategory;

fn info(id: &str) -> PlatformInfo {
    *platform::find(&PlatformId::new(id)).expect(id)
}

#[test]
fn fields_show_only_where_an_api_sets_the_title() {
    for id in ["twitch", "youtube", "kick"] {
        assert!(shows_fields(&info(id)), "{id}");
        assert!(
            api_note(&info(id)).contains("when you go live, once"),
            "{id}"
        );
    }
    for id in ["tiktok", "instagram", "owncast"] {
        assert!(!shows_fields(&info(id)), "{id}");
        assert!(api_note(&info(id)).starts_with("Open Record knows no official API"));
    }
    assert!(!shows_fields(&CUSTOM));
    assert_eq!(api_note(&CUSTOM), "A custom server has no title to set.");
}

#[test]
fn the_terms_line_names_the_platform_and_the_custom_server_has_none() {
    let line = terms_note(&info("twitch")).unwrap();
    assert!(
        line.starts_with("Open Record's catalog does not say whether Twitch"),
        "{line}"
    );
    assert_eq!(terms_note(&CUSTOM), None);
}

#[test]
fn the_check_follows_the_domain_and_the_platforms_api() {
    let mut choices = MetadataChoices::default();
    assert_eq!(
        choices.check(&info("twitch"), " Night run ", "509658"),
        Ok(StreamMetadata::new("Night run", "509658").unwrap())
    );
    assert_eq!(choices.error, None);
    assert_eq!(
        choices.check(&info("twitch"), "Night run", "Just Chatting"),
        Err("The category is an identifier, without spaces or control characters.".to_owned())
    );
    assert_eq!(
        choices.check(&info("twitch"), "Night run", "JustChatting"),
        Err("The category is the platform's number for it.".to_owned())
    );
    assert_eq!(
        choices.error.as_deref(),
        Some("The category is the platform's number for it.")
    );
    assert_eq!(
        choices.check(&info("youtube"), "Night run", ""),
        Err("This platform needs a title and a category together.".to_owned())
    );
    let long = "x".repeat(TITLE_MAX_CHARS + 1);
    assert_eq!(
        choices.check(&info("kick"), &long, ""),
        Err(format!(
            "The title is longer than {TITLE_MAX_CHARS} characters."
        ))
    );
    // Empty is always fine: nothing is set.
    assert_eq!(
        choices.check(&info("youtube"), "", ""),
        Ok(StreamMetadata::default())
    );
    // Without an API, what was saved stays as it is.
    let mut kept = MetadataChoices::new(StreamMetadata::new("Kept", "").unwrap());
    assert_eq!(
        kept.check(&info("tiktok"), "ignored", "ignored too"),
        Ok(StreamMetadata::new("Kept", "").unwrap())
    );
}

struct Rig {
    cx: VisualTestContext,
    view: Entity<SettingsView>,
    destinations: Arc<InMemoryDestinationRepository>,
}

fn open() -> Rig {
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    let mut app = TestAppContext::single();
    app.set_global(
        UiServices {
            destinations: Arc::clone(&destinations) as Arc<dyn DestinationRepository>,
            credentials: Arc::new(InMemoryCredentialStore::default()) as Arc<dyn CredentialStore>,
            ..UiServices::in_memory()
        }
        .with_destination_service(),
    );
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(900.0)), |_, cx| {
        let mut view = SettingsView::new(gpui::WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Destinations, cx);
        view
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frame(&mut cx);
    Rig {
        cx,
        view,
        destinations,
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

fn form_open(rig: &Rig) -> bool {
    rig.view.read_with(&rig.cx, |view, _| {
        matches!(view.destinations.flow, Flow::Form(_))
    })
}

fn field_of(
    rig: &Rig,
    pick: impl Fn(&super::super::Form) -> Entity<TextInput>,
) -> Entity<TextInput> {
    rig.view
        .read_with(&rig.cx, |view, _| match &view.destinations.flow {
            Flow::Form(form) => pick(form),
            _ => panic!("the form is open"),
        })
}

fn type_into(rig: &mut Rig, input: &Entity<TextInput>, text: &str) {
    let input = input.clone();
    rig.cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            let all = 0..input.text().encode_utf16().count();
            input.replace_text_in_range(Some(all), text, window, cx);
        });
    });
}

fn text_of(rig: &Rig, input: &Entity<TextInput>) -> String {
    rig.cx.read(|cx| input.read(cx).text().to_owned())
}

fn section_error(rig: &Rig) -> Option<String> {
    rig.view
        .read_with(&rig.cx, |view, _| match &view.destinations.flow {
            Flow::Form(form) => form.model.metadata.error.clone(),
            _ => None,
        })
}

/// Open the add form for Twitch with a channel and a key.
fn fill_twitch(rig: &mut Rig) {
    rig.view.update(&mut rig.cx, |view, cx| {
        view.open_form(FormModel::add(&info("twitch")), "nova_plays", "", cx);
    });
    frame(&mut rig.cx);
    let key = field_of(rig, |form| form.key.clone());
    type_into(rig, &key, "live_test_key_123");
}

#[test]
fn a_title_and_category_are_saved_shown_again_and_cleared() {
    let mut rig = open();
    fill_twitch(&mut rig);
    let title = field_of(&rig, |form| form.title.clone());
    let category = field_of(&rig, |form| form.category.clone());
    type_into(&mut rig, &title, "Night \"run\" 配信");
    type_into(&mut rig, &category, "509658");
    rig.view.update(&mut rig.cx, SettingsView::save_form);
    frame(&mut rig.cx);
    assert!(!form_open(&rig), "saved");
    let id = rig.destinations.list().unwrap()[0].id;
    assert_eq!(
        rig.destinations.metadata(id).unwrap(),
        Some(StreamMetadata::new("Night \"run\" 配信", "509658").unwrap())
    );

    // Editing shows them again.
    rig.view
        .update(&mut rig.cx, |view, cx| view.open_edit(id, cx));
    frame(&mut rig.cx);
    let title = field_of(&rig, |form| form.title.clone());
    let category = field_of(&rig, |form| form.category.clone());
    assert_eq!(text_of(&rig, &title), "Night \"run\" 配信");
    assert_eq!(text_of(&rig, &category), "509658");

    // Emptied, they are forgotten.
    type_into(&mut rig, &title, "");
    type_into(&mut rig, &category, "");
    rig.view.update(&mut rig.cx, SettingsView::save_form);
    frame(&mut rig.cx);
    assert!(!form_open(&rig));
    assert_eq!(rig.destinations.metadata(id).unwrap(), None);
}

#[test]
fn a_category_that_is_not_a_number_is_said_and_nothing_is_saved() {
    let mut rig = open();
    fill_twitch(&mut rig);
    let category = field_of(&rig, |form| form.category.clone());
    type_into(&mut rig, &category, "JustChatting");
    rig.view.update(&mut rig.cx, SettingsView::save_form);
    frame(&mut rig.cx);
    assert!(form_open(&rig), "refused");
    assert_eq!(
        section_error(&rig).as_deref(),
        Some("The category is the platform's number for it.")
    );
    assert_eq!(rig.destinations.list().unwrap().len(), 0, "nothing added");
    // Fixing it clears the refusal as the user types, and saves.
    type_into(&mut rig, &category, "33");
    assert_eq!(section_error(&rig), None);
    rig.view.update(&mut rig.cx, SettingsView::save_form);
    frame(&mut rig.cx);
    assert!(!form_open(&rig));
    let id = rig.destinations.list().unwrap()[0].id;
    assert_eq!(
        rig.destinations.metadata(id).unwrap(),
        Some(StreamMetadata::new("", "33").unwrap())
    );
}

#[test]
fn a_platform_without_an_api_saves_no_title() {
    let mut rig = open();
    rig.view.update(&mut rig.cx, |view, cx| {
        view.open_form(
            FormModel::add(&CUSTOM),
            "Backup",
            "rtmps://backup.example.invalid/app",
            cx,
        );
        view.set_form_protocol(openrecord_domain::stream::Protocol::Rtmps, cx);
    });
    frame(&mut rig.cx);
    // The fields exist but are not drawn; typed text is not used.
    let title = field_of(&rig, |form| form.title.clone());
    type_into(&mut rig, &title, "Not sent anywhere");
    rig.view.update(&mut rig.cx, SettingsView::save_form);
    frame(&mut rig.cx);
    assert!(!form_open(&rig));
    let id = rig.destinations.list().unwrap()[0].id;
    assert_eq!(rig.destinations.metadata(id).unwrap(), None);
}
