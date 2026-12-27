//! The accounts linked to destinations on the Accounts page, in GPUI's
//! test window (ADR-0040) over fake OAuth ports: nothing on screen, no
//! browser (the test platform records the URL it is asked to open), no
//! network and no system credential store.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, WeakEntity, Window,
};
use openrecord_application::cancellation::CancellationToken;
use openrecord_application::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use openrecord_application::ports::destinations::channels::PlatformChannels;
use openrecord_application::ports::destinations::{DestinationRepository, Secret};
use openrecord_application::ports::oauth::{
    OAuthEntropy, OAuthProviderConfig, OAuthTransport, PendingRedirect, ProviderErrorCode,
    RedirectConfig, RedirectListener, SystemOAuthClock, TokenGrant, TokenHint,
};
use openrecord_application::services::destinations::{DestinationDraft, DestinationService};
use openrecord_application::services::oauth::OAuthService;
use openrecord_domain::stream::Protocol;

use super::*;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::SettingsCategory;

/// More Tab presses than the page has stops.
const MOST_STOPS: usize = 80;

/// The destination the tests connect.
const DESTINATION: u64 = 3;

#[derive(Default)]
struct Platform {
    calls: AtomicUsize,
    refuse_refresh: Mutex<bool>,
    no_refresh_token: Mutex<bool>,
}

impl OAuthTransport for Platform {
    fn exchange_code(
        &self,
        _: &OAuthProviderConfig,
        _: &Secret,
        _: &Secret,
        _: &str,
    ) -> Result<TokenGrant, OAuthError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(TokenGrant {
            access_token: Secret::new("sample-access"),
            refresh_token: (!*self.no_refresh_token.lock().unwrap())
                .then(|| Secret::new("sample-refresh")),
            expires_in: Some(Duration::from_secs(3600)),
            scope: Some("stream:read".into()),
        })
    }

    fn refresh(&self, _: &OAuthProviderConfig, _: &Secret) -> Result<TokenGrant, OAuthError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if *self.refuse_refresh.lock().unwrap() {
            return Err(OAuthError::Rejected(ProviderErrorCode::InvalidGrant));
        }
        Ok(TokenGrant {
            access_token: Secret::new("sample-access-2"),
            refresh_token: None,
            expires_in: Some(Duration::from_secs(3600)),
            scope: None,
        })
    }

    fn revoke(&self, _: &OAuthProviderConfig, _: &Secret, _: TokenHint) -> Result<(), OAuthError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// A listener whose browser comes back with a code unless the sign-in
/// was cancelled first.
#[derive(Default)]
struct Listener {
    opened: AtomicUsize,
}

/// The redirect URI it answers.
#[derive(Debug)]
struct Pending(String);

impl RedirectListener for Listener {
    fn open(&self, _: &RedirectConfig) -> Result<Box<dyn PendingRedirect>, OAuthError> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Pending(
            "http://127.0.0.1:50000/oauth/callback".into(),
        )))
    }
}

impl PendingRedirect for Pending {
    fn redirect_uri(&self) -> &str {
        &self.0
    }

    fn wait(
        &mut self,
        _: &Secret,
        _: Duration,
        cancel: Option<&CancellationToken>,
    ) -> Result<Secret, OAuthError> {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err(OAuthError::Cancelled);
        }
        Ok(Secret::new("sample-code"))
    }
}

struct Entropy;

impl OAuthEntropy for Entropy {
    fn fill(&self, out: &mut [u8]) -> Result<(), OAuthError> {
        out.fill(9);
        Ok(())
    }

    fn sha256(&self, _: &[u8]) -> [u8; 32] {
        [2; 32]
    }
}

fn provider() -> OAuthProviderConfig {
    OAuthProviderConfig {
        authorization_endpoint: "https://id.example.test/authorize".into(),
        token_endpoint: "https://id.example.test/token".into(),
        revocation_endpoint: Some("https://id.example.test/revoke".into()),
        client_id: "sample-client".into(),
        client_secret: None,
        scopes: vec!["stream:read".into()],
        extra_authorization_parameters: Vec::new(),
        redirect: RedirectConfig::default(),
    }
}

fn twitch() -> Destination {
    Destination {
        id: DestinationId::from_raw(DESTINATION),
        platform: PlatformId::new("twitch"),
        channel: "sample".into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    }
}

pub(in crate::views::settings) struct Rig {
    platform: Arc<Platform>,
    listener: Arc<Listener>,
    pub cx: VisualTestContext,
    pub view: Entity<SettingsView>,
}

/// The services with sign-in set up on `platforms`, one Twitch
/// destination saved.
fn services(platforms: &[&str], platform: &Arc<Platform>, listener: &Arc<Listener>) -> UiServices {
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    destinations.upsert(twitch()).unwrap();
    let credentials = Arc::new(InMemoryCredentialStore::default());
    let oauth = OAuthService::new(
        Arc::clone(platform) as _,
        Arc::clone(listener) as _,
        Arc::new(Entropy),
        Arc::clone(&credentials) as _,
        Arc::new(SystemOAuthClock),
    );
    let providers: BTreeMap<PlatformId, OAuthProviderConfig> = platforms
        .iter()
        .map(|id| (PlatformId::new(*id), provider()))
        .collect();
    UiServices {
        destination_service: Arc::new(DestinationService::new(
            Arc::clone(&destinations) as _,
            Arc::clone(&credentials) as _,
        )),
        destinations: destinations as _,
        credentials: credentials as _,
        accounts: Some(Arc::new(AccountLinks::new(Arc::new(oauth), providers))),
        ..UiServices::in_memory()
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The Settings tab on its Accounts page over `services`.
fn open_with(services: UiServices, platform: Arc<Platform>, listener: Arc<Listener>) -> Rig {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Accounts, cx);
    });
    frame(&mut cx);
    frame(&mut cx);
    let rail = view.read_with(&cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(&mut cx);
    Rig {
        platform,
        listener,
        cx,
        view,
    }
}

fn open(platforms: &[&str]) -> Rig {
    let platform = Arc::new(Platform::default());
    let listener = Arc::new(Listener::default());
    let services = services(platforms, &platform, &listener);
    open_with(services, platform, listener)
}

pub(in crate::views::settings) fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

/// The page of a build that adds the channel `channels` reads on Twitch.
pub(in crate::views::settings) fn open_adding(channels: Arc<dyn PlatformChannels>) -> Rig {
    let platform = Arc::new(Platform::default());
    let listener = Arc::new(Listener::default());
    let mut services = services(&["twitch"], &platform, &listener);
    let links = services.accounts.take().and_then(Arc::into_inner).unwrap();
    services.accounts = Some(Arc::new(links.with_channels(channels)));
    open_with(services, platform, listener)
}

/// Press Tab until the control `name` of the destination has the focus.
fn tab_to(rig: &mut Rig, name: &str) {
    tab_to_control(rig, name, DESTINATION);
}

/// Press Tab until the first control `name` of a platform has the focus.
pub(in crate::views::settings) fn tab_to_platform(rig: &mut Rig, name: &str) {
    let index = rig.view.read_with(&rig.cx, |view, _| {
        (0..u64::try_from(view.catalog.len()).unwrap())
            .find(|index| view.focus.existing(name, *index).is_some())
    });
    tab_to_control(rig, name, index.expect("the control is drawn"));
}

fn tab_to_control(rig: &mut Rig, name: &str, index: u64) {
    for _ in 0..=MOST_STOPS {
        let target = rig
            .view
            .read_with(&rig.cx, |view, _| view.focus.existing(name, index));
        if target.is_some() && focused(&mut rig.cx) == target {
            return;
        }
        press(&mut rig.cx, "tab");
    }
    panic!("Tab never reached {name} in {MOST_STOPS} presses");
}

/// The destination's account as the view holds it: (linked, busy,
/// outcome).
fn link(rig: &Rig) -> (Option<bool>, Option<Busy>, Option<Outcome>) {
    rig.view.read_with(&rig.cx, |view, _| {
        view.accounts
            .links
            .get(&DestinationId::from_raw(DESTINATION))
            .map_or((None, None, None), |link| {
                (link.linked, link.busy, link.outcome.clone())
            })
    })
}

#[test]
fn every_line_is_said_in_both_languages() {
    let linked = Link {
        linked: Some(true),
        scope: Some("stream:read".into()),
        ..Link::default()
    };
    assert_eq!(
        status_text(&linked, Language::English),
        "Account connected, with access to stream:read"
    );
    assert_eq!(
        outcome_text(&Outcome::ForgottenHere, "Twitch", Language::English),
        "Disconnected here. Also remove Open Record's access on Twitch's own page."
    );
    assert_eq!(
        outcome_text(
            &Outcome::SignInFailed(OAuthError::TimedOut),
            "Twitch",
            Language::English
        ),
        "The sign-in did not finish: the sign-in timed out"
    );
    for language in Language::ALL {
        for busy in [None, Some(Busy::SigningIn), Some(Busy::Refreshing)] {
            for linked in [None, Some(false), Some(true)] {
                let link = Link {
                    linked,
                    busy,
                    ..Link::default()
                };
                assert_ne!(status_text(&link, language), "");
            }
        }
    }
}

#[gpui::test]
fn showing_the_page_opens_no_browser_listener_or_platform() {
    let mut rig = open(&["twitch"]);
    frame(&mut rig.cx);
    assert_eq!(rig.cx.opened_url(), None);
    assert_eq!(rig.listener.opened.load(Ordering::SeqCst), 0);
    assert_eq!(rig.platform.calls.load(Ordering::SeqCst), 0);
    // The destination was read, with no account.
    assert_eq!(link(&rig), (Some(false), None, None));
}

#[gpui::test]
fn connect_opens_the_sign_in_page_and_links_the_account() {
    let mut rig = open(&["twitch"]);
    tab_to(&mut rig, CONNECT_FOCUS);
    press(&mut rig.cx, "enter");

    let opened = rig.cx.opened_url().expect("the browser was asked");
    assert!(
        opened.starts_with("https://id.example.test/authorize?"),
        "{opened}"
    );
    assert_eq!(rig.listener.opened.load(Ordering::SeqCst), 1);
    assert_eq!(link(&rig), (Some(true), None, None));
    let scope = rig.view.read_with(&rig.cx, |view, _| {
        view.accounts.links[&DestinationId::from_raw(DESTINATION)]
            .scope
            .clone()
    });
    assert_eq!(scope.as_deref(), Some("stream:read"));

    // Refresh asks the platform, and says it still accepts the sign-in.
    tab_to(&mut rig, REFRESH_FOCUS);
    press(&mut rig.cx, "enter");
    assert_eq!(link(&rig), (Some(true), None, Some(Outcome::Refreshed)));

    // Disconnect revokes it.
    tab_to(&mut rig, DISCONNECT_FOCUS);
    press(&mut rig.cx, "enter");
    assert_eq!(link(&rig), (Some(false), None, Some(Outcome::Revoked)));
    tab_to(&mut rig, CONNECT_FOCUS);
}

#[gpui::test]
fn an_account_lines_up_with_its_platform() {
    let mut rig = open(&["twitch"]);
    tab_to(&mut rig, CONNECT_FOCUS);
    press(&mut rig.cx, "enter");
    let mut at = |name| rig.cx.debug_bounds(name).expect(name);
    assert_eq!(
        at("account-actions-3").right(),
        at("platform-actions-twitch").right()
    );
    assert_eq!(
        at("account-words-3").left(),
        at("platform-words-twitch").left()
    );
}

#[gpui::test]
fn a_refused_refresh_asks_to_connect_again() {
    let mut rig = open(&["twitch"]);
    tab_to(&mut rig, CONNECT_FOCUS);
    press(&mut rig.cx, "enter");
    *rig.platform.refuse_refresh.lock().unwrap() = true;
    tab_to(&mut rig, REFRESH_FOCUS);
    press(&mut rig.cx, "enter");
    assert_eq!(link(&rig), (Some(false), None, Some(Outcome::Relink)));
}

#[gpui::test]
fn refreshing_a_sign_in_nothing_can_renew_keeps_it_connected() {
    let mut rig = open(&["twitch"]);
    *rig.platform.no_refresh_token.lock().unwrap() = true;
    tab_to(&mut rig, CONNECT_FOCUS);
    press(&mut rig.cx, "enter");
    tab_to(&mut rig, REFRESH_FOCUS);
    press(&mut rig.cx, "enter");
    assert_eq!(link(&rig), (Some(true), None, Some(Outcome::NotRenewable)));
}

#[gpui::test]
fn a_destination_added_under_a_freed_identifier_has_no_account() {
    let mut rig = open(&["twitch"]);
    tab_to(&mut rig, CONNECT_FOCUS);
    press(&mut rig.cx, "enter");
    assert_eq!(link(&rig), (Some(true), None, None));

    let service = rig
        .cx
        .update(|_, cx| Arc::clone(&cx.global::<UiServices>().destination_service));
    let removed = DestinationId::from_raw(DESTINATION);
    let before = rig.platform.calls.load(Ordering::SeqCst);
    rig.view.update(&mut rig.cx, |view, cx| {
        view.select(SettingsCategory::Destinations, cx);
        view.remove_destination(removed, cx);
    });
    frame(&mut rig.cx);
    // The refresh token and the access token are revoked at the platform
    // first: forgotten here alone, they would stay valid there.
    let revoked = rig.platform.calls.load(Ordering::SeqCst) - before;
    assert_eq!(revoked, 2);
    let draft = DestinationDraft {
        platform: PlatformId::new("twitch"),
        channel: "again".into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    };
    // Identifiers start again at 1 in the empty list.
    while service.add(&draft, None).unwrap() != removed {}

    rig.view.update(&mut rig.cx, |view, cx| {
        view.select(SettingsCategory::Accounts, cx);
    });
    frame(&mut rig.cx);
    assert_eq!(link(&rig), (Some(false), None, None));
}

#[gpui::test]
fn a_sign_in_waiting_for_the_browser_can_be_cancelled() {
    let mut rig = open(&["twitch"]);
    rig.view.update(&mut rig.cx, |view, cx| {
        view.connect_account(twitch(), cx);
    });
    assert_eq!(link(&rig), (Some(false), Some(Busy::SigningIn), None));
    while rig.cx.opened_url().is_none() {
        assert!(rig.cx.executor().tick(), "the browser was asked");
    }
    rig.view.update(&mut rig.cx, |view, cx| {
        view.cancel_sign_in(DestinationId::from_raw(DESTINATION), cx);
    });
    frame(&mut rig.cx);
    assert_eq!(link(&rig), (Some(false), None, None));
    assert_eq!(rig.platform.calls.load(Ordering::SeqCst), 0);
}

#[gpui::test]
fn a_sign_in_cancelled_before_the_browser_opens_never_opens_it() {
    let mut rig = open(&["twitch"]);
    rig.view.update(&mut rig.cx, |view, cx| {
        view.connect_account(twitch(), cx);
        view.cancel_sign_in(DestinationId::from_raw(DESTINATION), cx);
    });
    frame(&mut rig.cx);
    assert!(rig.cx.opened_url().is_none());
    assert_eq!(link(&rig), (Some(false), None, None));
    assert_eq!(rig.platform.calls.load(Ordering::SeqCst), 0);
}

#[gpui::test]
fn leaving_the_page_cancels_a_sign_in_that_waits() {
    let mut rig = open(&["twitch"]);
    rig.view.update(&mut rig.cx, |view, cx| {
        view.connect_account(twitch(), cx);
        view.select(SettingsCategory::Appearance, cx);
    });
    frame(&mut rig.cx);
    assert_eq!(link(&rig), (Some(false), None, None));
    assert_eq!(rig.platform.calls.load(Ordering::SeqCst), 0);
}

#[gpui::test]
fn a_platform_without_a_sign_in_set_up_lists_no_destination() {
    let mut rig = open(&["youtube"]);
    frame(&mut rig.cx);
    let listed = rig.view.read_with(&rig.cx, |view, _| {
        view.accounts.of_platform("twitch").count()
    });
    assert_eq!(listed, 0);
    assert_eq!(link(&rig), (None, None, None));
    assert_eq!(rig.listener.opened.load(Ordering::SeqCst), 0);
}

#[gpui::test]
fn without_sign_in_nothing_is_read() {
    let platform = Arc::new(Platform::default());
    let listener = Arc::new(Listener::default());
    let services = UiServices {
        accounts: None,
        ..services(&["twitch"], &platform, &listener)
    };
    let mut rig = open_with(services, platform, listener);
    frame(&mut rig.cx);
    let unread = rig.view.read_with(&rig.cx, |view, _| {
        matches!(view.accounts.listing, Listing::Unread)
    });
    assert!(unread);
    assert_eq!(rig.cx.opened_url(), None);
}

#[test]
fn the_page_names_the_browser_only_where_a_connect_opens_it() {
    use crate::views::settings::accounts::{page_note_key, sign_in_platforms};
    use openrecord_domain::platform::PLATFORMS;

    let platform = Arc::new(Platform::default());
    let listener = Arc::new(Listener::default());
    let listed = sign_in_platforms(PLATFORMS);
    let key = |platforms: &[&str]| {
        let services = services(platforms, &platform, &listener);
        page_note_key(services.accounts.as_ref(), &listed)
    };
    assert_eq!(key(&["twitch"]), Key::AccountsBrowserNote);
    // Set up for no platform, as when no provider file ships.
    assert_eq!(key(&[]), Key::AccountsNoneSetUp);
    assert_eq!(page_note_key(None, &listed), Key::AccountsUnavailable);
}
