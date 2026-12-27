//! Connect on a platform's row, over the fake sign-in of the account
//! links' tests: no browser, network or system credential store.

use openrecord_application::ports::destinations::channels::{PlatformChannels, SignedInChannel};
use openrecord_application::ports::destinations::Secret;

use super::super::account_links::tests::{open_adding, press, tab_to_platform, Rig};
use super::*;

/// Gives `0` for Twitch.
struct Channels(Result<&'static str, ChannelReadError>);

impl PlatformChannels for Channels {
    fn covers(&self, platform: &PlatformId) -> bool {
        platform.as_str() == "twitch"
    }

    fn read(
        &self,
        _: &PlatformId,
        _: &Secret,
        _: &str,
    ) -> Result<SignedInChannel, ChannelReadError> {
        self.0.map(|name| SignedInChannel {
            name: name.into(),
            server_url: None,
            stream_key: Secret::new("live_1"),
        })
    }
}

fn said(rig: &Rig) -> Option<(String, bool)> {
    rig.view.read_with(&rig.cx, |view, _| {
        let adding = view.accounts.adding.get("twitch")?;
        assert!(!adding.busy);
        adding.said.clone()
    })
}

#[gpui::test]
fn connect_adds_the_channel_with_its_key() {
    let mut rig = open_adding(Arc::new(Channels(Ok("nova"))));
    tab_to_platform(&mut rig, ADD_FOCUS);
    press(&mut rig.cx, "enter");
    let opened = rig.cx.opened_url().expect("the browser was asked");
    assert!(opened.starts_with("https://id.example.test/authorize?"));
    let (said, failed) = said(&rig).unwrap();
    assert!(
        !failed && said.contains("nova") && !said.contains("live_1"),
        "{said}"
    );
    let (listed, linked) = rig.cx.update(|_, cx| {
        let services = cx.global::<UiServices>();
        let listed = services.destination_service.list().unwrap();
        let added = listed.iter().find(|d| d.channel == "nova").unwrap().id;
        assert!(services.destination_service.has_stream_key(added).unwrap());
        let links = services.accounts.as_ref().unwrap();
        (listed.len(), links.is_linked(added))
    });
    // Beside the one the tests start with, whose name differs.
    assert_eq!((listed, linked), (2, Ok(true)));
}

#[gpui::test]
fn an_account_that_cannot_stream_adds_nothing_and_says_what_to_do() {
    let mut rig = open_adding(Arc::new(Channels(Err(ChannelReadError::NotAllowed))));
    tab_to_platform(&mut rig, ADD_FOCUS);
    press(&mut rig.cx, "enter");
    let (said, failed) = said(&rig).unwrap();
    assert!(failed && said.contains("Twitch"), "{said}");
    let listed = rig
        .cx
        .update(|_, cx| cx.global::<UiServices>().destination_service.list());
    assert_eq!(listed.unwrap().len(), 1);
}

#[gpui::test]
fn tiktok_opens_its_own_page_and_no_sign_in() {
    let mut rig = open_adding(Arc::new(Channels(Ok("nova"))));
    tab_to_platform(&mut rig, KEY_PAGE_FOCUS);
    press(&mut rig.cx, "enter");
    let opened = rig.cx.opened_url().unwrap();
    assert!(
        opened.starts_with("https://livecenter.tiktok.com/"),
        "{opened}"
    );
}
