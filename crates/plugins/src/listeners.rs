//! The sounds of the mixer a running plugin listens to (ADR-0459).
//!
//! What is heard goes from the thread of the analysis straight to the
//! plugin's writer thread. One message for each listener waits there at
//! most: while it does, what is heard next is left out, so a plugin behind
//! is told what is newest and never what has waited.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::sound_analysis::{
    AnalysisError, AnalysisWanted, Listening, SoundAnalysis, SoundHeard, SoundListener,
};
use openrecord_application::ports::sound_choices::SoundChoice;

use crate::media::{Alone, Outbound};
use crate::protocol::{Call, HostMessage, Outcome, Refusal};

/// The listeners of one process, by the number the plugin gave. Dropped
/// with it, they stop.
#[derive(Debug, Default)]
pub(crate) struct Listeners(BTreeMap<u32, Heard>);

/// One listener of the plugin's.
#[derive(Debug)]
struct Heard {
    ear: Arc<Ear>,
    /// Kept: dropped, the analysis stops.
    _listening: Box<dyn Listening>,
}

impl Drop for Heard {
    fn drop(&mut self) {
        // Once this returns nothing more is sent: what the plugin is told
        // after the reply is what it asked for last.
        *self.ear.open.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Sends what is heard to the plugin.
#[derive(Debug)]
struct Ear {
    listener: u32,
    /// Held while a message is queued, which never waits.
    open: Mutex<Option<SyncSender<Outbound>>>,
    waits: Arc<AtomicBool>,
}

impl SoundListener for Ear {
    fn heard(&self, heard: SoundHeard) -> bool {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let (Some(outbound), Some(alone)) = (&*open, Alone::take(&self.waits)) else {
            return false;
        };
        let message = HostMessage::Spectrum {
            listener: self.listener,
            time_us: heard.time_us,
            peak: heard.peak.to_vec(),
            rms: heard.rms.to_vec(),
            bands: heard.bands,
            wave: heard.wave,
        };
        outbound.try_send(Outbound::alone(message, alone)).is_ok()
    }
}

impl Listeners {
    /// Do `call`, a well-formed [`Call::Listen`] or [`Call::StopListening`]
    /// of a plugin that may listen, reached by `outbound`.
    pub(crate) fn answer(
        &mut self,
        call: &Call,
        analysis: &dyn SoundAnalysis,
        outbound: SyncSender<Outbound>,
    ) -> Outcome {
        match call {
            Call::Listen {
                listener,
                sound,
                bands,
                wave,
                per_second,
            } => {
                let Some(sound) = SoundChoice::parse(sound) else {
                    return Outcome::Refused(Refusal::Invalid);
                };
                let wanted = AnalysisWanted {
                    sound,
                    bands: *bands,
                    wave: *wave,
                    per_second: *per_second,
                };
                self.listen(*listener, wanted, analysis, outbound)
            }
            Call::StopListening { listener } => {
                self.0.remove(listener);
                Outcome::Done
            }
            _ => Outcome::Refused(Refusal::Invalid),
        }
    }

    /// On an error the listener goes on as it was.
    fn listen(
        &mut self,
        listener: u32,
        wanted: AnalysisWanted,
        analysis: &dyn SoundAnalysis,
        outbound: SyncSender<Outbound>,
    ) -> Outcome {
        let ear = Arc::new(Ear {
            listener,
            open: Mutex::new(Some(outbound)),
            waits: Arc::default(),
        });
        match analysis.listen(wanted, Arc::clone(&ear) as Arc<dyn SoundListener>) {
            Ok(listening) => {
                // The one before is dropped after: the same sound stays open.
                let heard = Heard {
                    ear,
                    _listening: listening,
                };
                self.0.insert(listener, heard);
                Outcome::Done
            }
            Err(AnalysisError::TooManySounds) => Outcome::Refused(Refusal::OverQuota),
            Err(AnalysisError::Unavailable) => Outcome::Refused(Refusal::Failed),
        }
    }
}

#[cfg(test)]
#[path = "listeners_tests.rs"]
mod tests;
