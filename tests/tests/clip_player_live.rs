//! What the Library's player costs on a real file: the processor it takes
//! while it plays, the memory it holds, and where a seek lands. Silent, no
//! window. Ignored: it measures the file named by `OPENRECORD_CLIP`.

#![cfg(windows)]

#[path = "../../crates/audio/tests/support/process.rs"]
mod process;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::clip_player::{ClipPhase, ClipPlayer};
use openrecord_application::services::clip_player::ClipPlayerService;
use openrecord_capture::video_file::MediaFoundationVideoFiles;

fn busy() -> Duration {
    process::cpu_time().expect("the times of this process")
}

#[test]
#[ignore = "measures the file named by OPENRECORD_CLIP"]
fn what_playing_a_file_costs() {
    let Some(file) = std::env::var_os("OPENRECORD_CLIP").map(PathBuf::from) else {
        eprintln!("SKIPPED: OPENRECORD_CLIP names no file");
        return;
    };
    let mib = || process::private_bytes().unwrap_or(0) / (1 << 20);
    println!("start: {} MiB private", mib());
    let player = ClipPlayerService::new(Arc::new(MediaFoundationVideoFiles::new()), None);
    for room in [(1200, 675), (2400, 1350)] {
        player.open(&file, room);
        let opened = Instant::now();
        while player.state().phase == ClipPhase::Opening {
            assert!(opened.elapsed() < Duration::from_secs(20), "it opens");
            std::thread::sleep(Duration::from_millis(2));
        }
        println!(
            "room {room:?}: opened in {:?}, {:?}",
            opened.elapsed(),
            player.state()
        );
        player.play();
        std::thread::sleep(Duration::from_millis(500));
        let (since, before) = (Instant::now(), busy());
        let first = player.picture().map_or(0, |picture| picture.sequence);
        std::thread::sleep(Duration::from_secs(5));
        let share = busy().saturating_sub(before).as_secs_f64() / since.elapsed().as_secs_f64();
        let shown = player.picture().map_or(0, |picture| picture.sequence) - first;
        println!(
            "playing: {:.0} % of a core, {shown} pictures in 5 s, {} MiB private",
            share * 100.0,
            mib()
        );
        player.pause();
        let asked = Instant::now();
        player.seek(Duration::from_secs(40));
        std::thread::sleep(Duration::from_secs(2));
        println!(
            "sought 40 s: at {:?} ({:?})",
            player.state().position,
            asked.elapsed()
        );
        player.close();
        player.wait_closed();
        println!("closed: {} MiB private", mib());
    }
}
