//! Why a video, a playlist or an audio file is not heard, in its item's
//! menu (ADR-0333): it has no sound, its sound cannot be read, or the
//! mixer has no room for its input.
//!
//! The rail asks the routing about once a second, on the background
//! executor as every call to it, what the engine could not play
//! ([`AudioRoutingService::scene_sound_troubles`]). The menu says it only
//! of a file the source still plays: another one was not tried yet.
//!
//! [`AudioRoutingService::scene_sound_troubles`]: openrecord_application::services::audio_routing::AudioRoutingService::scene_sound_troubles

use std::collections::{HashMap, HashSet};
use std::path::Path;

use gpui::{Context, Task};
use openrecord_application::ports::audio_engine::{SoundProblem, SoundTrouble};
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::ItemContent;
use openrecord_domain::source::SourceKind;

use super::menus::MenuLine;
use super::source_status::STATUS_INTERVAL;
use super::ScenesRail;
use crate::locale::{current, fill, text, Key};
use crate::services::UiServices;
use crate::views::production::selection::ItemOn;

/// The files that were not heard, by source, and the sources without an
/// input, as last read, and what reads them again.
#[derive(Default)]
pub(super) struct SoundNotes {
    troubles: HashMap<SourceId, SoundTrouble>,
    without_room: HashSet<SourceId>,
    _poll: Option<Task<()>>,
}

/// Read the troubles now and every [`STATUS_INTERVAL`] while the rail
/// lives.
pub(super) fn follow(cx: &mut Context<'_, ScenesRail>) -> SoundNotes {
    let poll = cx.spawn(async move |rail, cx| loop {
        let Ok(routing) = rail.read_with(cx, |_, cx| {
            cx.try_global::<UiServices>()
                .and_then(|services| services.audio.routing.clone())
        }) else {
            return;
        };
        if let Some(routing) = routing {
            let read = cx.background_executor().spawn(async move {
                let without_room = routing.scene_sounds_without_room();
                (routing.scene_sound_troubles(), without_room)
            });
            let (troubles, without_room) = read.await;
            let troubles = troubles.into_iter().collect();
            let without_room = without_room.into_iter().collect();
            let kept = rail.update(cx, |rail, cx| {
                let sounds = &mut rail.sounds;
                if sounds.troubles != troubles || sounds.without_room != without_room {
                    sounds.troubles = troubles;
                    sounds.without_room = without_room;
                    cx.notify();
                }
            });
            if kept.is_err() {
                return;
            }
        }
        cx.background_executor().timer(STATUS_INTERVAL).await;
    });
    SoundNotes {
        _poll: Some(poll),
        ..SoundNotes::default()
    }
}

/// The sentence of `trouble` for the source `kind`, in the language of the
/// moment: with the file's name in a playlist. `None` when the source does
/// not play that file any more.
fn sentence(kind: &SourceKind, trouble: &SoundTrouble) -> Option<String> {
    let path = trouble.path.as_str();
    let (plays, listed) = match kind {
        SourceKind::AudioFile(audio) => (audio.file.as_deref() == Some(path), false),
        SourceKind::VideoFile(video) => (video.file.as_deref() == Some(path), false),
        SourceKind::MediaPlaylist(playlist) => {
            (playlist.files.iter().any(|file| file == path), true)
        }
        _ => (false, false),
    };
    if !plays {
        return None;
    }
    let language = current();
    let problem = text(
        match trouble.problem {
            SoundProblem::NoSound => Key::MediaSoundNone,
            SoundProblem::Format => Key::MediaSoundFormat,
            SoundProblem::Missing => Key::MediaSoundMissing,
            SoundProblem::Unreadable => Key::MediaSoundUnreadable,
        },
        language,
    );
    let name = Path::new(path).file_name().filter(|_| listed);
    Some(name.map_or_else(
        || problem.to_owned(),
        |name| {
            let name = name.to_string_lossy();
            fill(
                Key::MediaSoundOfFile,
                language,
                &[("name", &name), ("problem", problem)],
            )
        },
    ))
}

impl ScenesRail {
    /// Why the file the item `item` shows is not heard, as a line of its
    /// menu.
    pub(super) fn sound_lines(&self, item: ItemOn) -> Option<MenuLine> {
        let &ItemContent::Source(source) = &self.item_on(item)?.content else {
            return None;
        };
        if self.sounds.without_room.contains(&source) {
            let full = text(Key::MediaSoundNoRoom, current());
            return Some(MenuLine::Caption(full.to_owned()));
        }
        let trouble = self.sounds.troubles.get(&source)?;
        let kind = &self.snapshot.source(source)?.kind;
        sentence(kind, trouble).map(MenuLine::Caption)
    }
}
