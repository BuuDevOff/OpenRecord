//! The full-screen game drawn by the canvas for the clips (ADR-0364): an
//! input of its own, open only while the clips ask for the game, fitted
//! into the canvas over black. The scene's own inputs stay open meanwhile,
//! so that it is back at the next frame.

use std::collections::HashSet;
use std::sync::Arc;

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::SceneCollection;
use openrecord_domain::source::{CaptureTarget, Source, SourceKind};
use openrecord_media_core::Timestamp;

use super::Laid;
use crate::ports::capture::GAME_SOURCE_ID;
use crate::ports::compositor::{Layer, Rect, Scene};
use crate::services::game_picture::GamePicture;
use crate::services::scene_sources::inputs::Inputs;

/// The one source of [`GameView`]'s own collection.
const GAME: SourceId = SourceId::from_raw(1);

/// What draws the game.
pub(super) struct GameView {
    picture: Arc<GamePicture>,
    inputs: Inputs,
    collection: SceneCollection,
    needed: HashSet<SourceId>,
}

impl GameView {
    /// Draws the game while `picture` asks for it, captured by `inputs`.
    /// `None` when its source cannot be made.
    pub(super) fn new(picture: Arc<GamePicture>, inputs: Inputs) -> Option<Self> {
        let source = Source::new(
            GAME,
            "Game",
            SourceKind::Window {
                target: Some(CaptureTarget {
                    key: GAME_SOURCE_ID.to_owned(),
                    label: "Game".to_owned(),
                }),
                cursor: true,
            },
        );
        let collection =
            SceneCollection::from_parts("Game".to_owned(), vec![source], Vec::new()).ok()?;
        Some(Self {
            picture,
            inputs,
            collection,
            needed: HashSet::new(),
        })
    }

    /// The game laid out on a canvas of `size` for the frame of `pts`, when
    /// it is asked for and one is in front.
    pub(super) fn lay_out(&mut self, size: Size, pts: Timestamp) -> Option<Laid> {
        let wanted = self.picture.is_wanted();
        if !wanted && self.needed.is_empty() {
            return None;
        }
        if wanted {
            self.needed.insert(GAME);
        } else {
            self.needed.clear();
        }
        self.inputs.poll();
        self.inputs.reconcile(&self.collection, &self.needed);
        let (sources, infos) = self.inputs.frames();
        let info = infos.get(&GAME)?;
        let rect = fitted(info.size, size)?;
        let layer = Layer::new(info.index, rect);
        self.picture.compose(pts).then(|| Laid {
            scene: Scene {
                background: [0, 0, 0],
                layers: vec![layer],
            },
            chains: Vec::new(),
            sources,
            outgoing: None,
            over: crate::services::scene_sources::over::Over::default(),
        })
    }

    pub(super) fn close(&mut self) {
        self.inputs.close_all();
    }
}

/// The frame laid out last is composed: what it was drawn from may go back.
pub(super) fn lay_by(inputs: &mut Inputs, game: Option<&mut GameView>) {
    inputs.lay_by();
    if let Some(game) = game {
        game.inputs.lay_by();
    }
}

/// `picture` as large as `canvas` holds it whole, centred.
#[allow(clippy::cast_precision_loss)]
fn fitted(picture: Size, canvas: Size) -> Option<Rect> {
    if picture.width == 0 || picture.height == 0 {
        return None;
    }
    let (width, height) = (picture.width as f32, picture.height as f32);
    let (across, down) = (canvas.width as f32, canvas.height as f32);
    let scale = (across / width).min(down / height);
    let (width, height) = (width * scale, height * scale);
    Some(Rect::new(
        (across - width) / 2.0,
        (down - height) / 2.0,
        width,
        height,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_is_whole_and_centred_whatever_its_shape() {
        let canvas = Size::new(1920, 1080);
        let rect = |width, height| fitted(Size::new(width, height), canvas).unwrap();
        assert_eq!(rect(1920, 1080), Rect::new(0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(rect(2560, 1440), Rect::new(0.0, 0.0, 1920.0, 1080.0));
        // Wider than the canvas: bars above and below.
        let wide = rect(3840, 1080);
        assert_eq!(wide, Rect::new(0.0, 270.0, 1920.0, 540.0));
        // Taller: bars on the sides.
        let tall = rect(1080, 1080);
        assert_eq!(tall, Rect::new(420.0, 0.0, 1080.0, 1080.0));
        assert_eq!(fitted(Size::new(0, 1080), canvas), None);
    }
}
