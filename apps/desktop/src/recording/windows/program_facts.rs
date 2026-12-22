//! What Record and Go Live do on the video path in use, as Settings says
//! it (ADR-0292): known once the program has chosen its path, never
//! probed for it.

use openrecord_application::services::encoder_settings::program_facts::ProgramFacts;

use super::super::plan::VideoPath;
use super::WindowsProgram;

impl VideoPath {
    /// Every path composes the canvases (ADR-0321). An H.264 encoder
    /// serves Record and Go Live alone, its rate switched while it runs;
    /// rav1e takes the canvases small, one for each output
    /// (ADR-0090, ADR-0262).
    #[must_use]
    pub const fn program_facts(self) -> ProgramFacts {
        ProgramFacts {
            draws_canvases: true,
            encodes_small: self.encodes_small(),
            shares_encoder: self.switches_rate(),
        }
    }
}

impl WindowsProgram {
    /// The facts of the path the program chose, if it has.
    pub(super) fn facts_now(&self) -> Option<ProgramFacts> {
        Some(self.prepared.get()?.path.program_facts())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
    use openrecord_media_core::SystemMediaClock;

    use super::super::super::program_record::encoder_place::ProgramEncode;
    use super::super::{EncoderChoice, ProgramEncoder};
    use super::*;

    #[test]
    fn the_facts_follow_what_record_and_go_live_do_on_each_path() {
        for path in VideoPath::ALL {
            // Record joins the program's encoder where its rate switches.
            assert_eq!(
                path.program_facts().shares_encoder,
                ProgramEncode::of_path(path).switches_rate,
                "{path:?}"
            );
        }
        for (path, canvas) in [
            (VideoPath::NvencH264, (1920, 1080)),
            (
                VideoPath::MediaFoundationH264 { hardware: true },
                (1920, 1080),
            ),
            (VideoPath::SoftwareAv1, (640, 360)),
        ] {
            let facts = path.program_facts();
            assert!(facts.draws_canvases);
            assert_eq!(path.encoded_size((1920, 1080)), canvas);
            assert_eq!(facts.encodes_small, canvas != (1920, 1080));
        }
    }

    #[test]
    fn settings_reads_the_facts_once_the_program_chose_its_path() {
        let program = Arc::new(WindowsProgram::new(
            EncoderChoice::Software,
            None,
            Arc::new(SystemMediaClock::new()),
        ));
        let source = ProgramEncoder::new(Arc::clone(&program));
        assert_eq!(source.program_facts(), None, "nothing probed for it");
        // What the first status of Record or Go Live does.
        assert!(!program.records());
        assert_eq!(
            source.program_facts(),
            Some(VideoPath::SoftwareAv1.program_facts())
        );
    }
}
