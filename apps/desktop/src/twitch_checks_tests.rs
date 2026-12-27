//! The hourly check over a sign-in played in memory.

use std::sync::Arc;

use super::*;
use crate::stream_titles::tests::{channel, services};

#[test]
fn only_connected_twitch_accounts_are_checked_and_a_refused_one_is_renewed() {
    let services = services();
    channel(&services, false);
    let links = Arc::clone(services.accounts.as_ref().unwrap());
    let mut asked = 0;
    let mut check_with = |status| {
        check(&links, services.destinations.as_ref(), |token| {
            assert_eq!(token.expose(), "sample-access");
            asked += 1;
            status
        });
    };
    check_with(Some(200));
    let linked = channel(&services, true);
    for answer in [Some(200), None, Some(401)] {
        check_with(answer);
        assert_eq!(links.is_linked(linked), Ok(true));
    }
    assert_eq!(asked, 3);
}
