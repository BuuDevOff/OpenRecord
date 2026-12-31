//! The scenes as plugins read them: the one on air is the PC canvas's
//! Program, the scene a recording's `{scene}` names.

use super::StudioService;
use crate::ports::recorder::SceneOnAir;
use crate::ports::scene_names::{SceneNames, ScenesNow};

impl SceneNames for StudioService {
    fn revision(&self) -> (u64, u64) {
        (self.revision(), self.scenes.revision())
    }

    fn now(&self) -> ScenesNow {
        let scenes = self.scenes.snapshot();
        ScenesNow {
            active: self.scene_on_air(),
            names: scenes.scenes().iter().map(|one| one.name.clone()).collect(),
        }
    }
}
