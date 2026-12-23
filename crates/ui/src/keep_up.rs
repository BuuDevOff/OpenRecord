//! Telling the user that the software encoder does not keep up
//! (ADR-0349).
//!
//! Every [`PERIOD`] the window reads, off the UI thread, how many frames
//! the running outputs handled and left out. When [`KeepUp`] judges that
//! the encoder of this computer's processor stays behind, one
//! notification says how much is left out, that the sound is whole, and
//! what to change. An encoder on a graphics card has other causes and
//! other remedies: nothing is said here for it.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context};
use openrecord_application::services::software_encoding::{
    Behind, KeepUp, KeepUpAdvice, SoftwareEncoding,
};

use crate::locale::{self, fill, text, Key, Language};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;

/// Between two readings of the outputs' frames.
pub(crate) const PERIOD: Duration = Duration::from_secs(1);

/// Follow the outputs of the [`UiServices`] for as long as the entity of
/// `cx` lives.
pub(crate) fn follow<V: 'static>(cx: &mut Context<'_, V>) {
    let Some(services) = cx.try_global::<UiServices>() else {
        return;
    };
    let meters = Arc::clone(&services.output_meters);
    let encoder = Arc::clone(&services.output_encoder);
    cx.spawn(async move |this, cx| {
        let executor = cx.background_executor().clone();
        let mut keep_up = KeepUp::default();
        loop {
            executor.timer(PERIOD).await;
            let read = Arc::clone(&meters);
            let dropped = executor.spawn(async move { read.sample().dropped }).await;
            let told = keep_up
                .read(dropped)
                .and_then(|behind| Some((behind, encoder.software_encoding()?)));
            let alive = this.update(cx, |_, cx| {
                if let Some((behind, encoding)) = told {
                    tell(behind, encoding, cx);
                }
            });
            if alive.is_err() {
                break;
            }
        }
    })
    .detach();
}

fn tell(behind: Behind, encoding: SoftwareEncoding, cx: &mut App) {
    let language = locale::language(cx);
    notifications::post(notice(behind, encoding.advice(), language), cx);
}

/// The notification, in `language`.
fn notice(behind: Behind, advice: KeepUpAdvice, language: Language) -> Notification {
    let title = fill(
        Key::SoftwareBehind,
        language,
        &[("percent", &behind.percent.to_string())],
    );
    let advice = match advice {
        KeepUpAdvice::FasterPreset => Key::SoftwareBehindFasterPreset,
        KeepUpAdvice::SmallerPicture => Key::SoftwareBehindSmallerPicture,
        KeepUpAdvice::LessWork => Key::SoftwareBehindLessWork,
    };
    Notification::new(NotificationTone::Warning, title).with_body(text(advice, language))
}

#[cfg(test)]
#[path = "keep_up_tests.rs"]
mod tests;
