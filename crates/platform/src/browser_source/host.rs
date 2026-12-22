//! The page's side of the pipe (ADR-0313): open the page the app asks
//! for, send its pictures at most at the rate asked, and end with the
//! pipe.
//!
//! What draws the page is behind [`PageView`], so this is tested without a
//! browser.

use std::io::{Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use super::protocol::{FromHost, HostProblem, Opening, ProtocolError, ToHost};

/// How often a process with nothing to say tells the app it runs.
const ALIVE_EVERY: Duration = Duration::from_secs(1);

/// How long a process waits to be told what to open.
const FIRST_MESSAGE: Duration = Duration::from_secs(30);

/// What a page did during a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageNews {
    /// It loaded.
    Loaded,
    /// It shows nothing, and why.
    Problem(HostProblem),
    /// What draws it ended: the process ends too.
    Ended,
}

/// A page being drawn, all from one thread.
pub trait PageView {
    /// Let the page run until about `until`, then take its picture: its
    /// rows of straight BGRA are put in `rows`, and `true` returned, when
    /// it changed since the last one. What happened is added to `news`.
    fn turn(&mut self, until: Instant, rows: &mut Vec<u8>, news: &mut Vec<PageNews>) -> bool;

    /// Load the page again.
    fn reload(&mut self);
}

/// How often the pictures of a page are looked at: less than a frame of a
/// 120 Hz display.
const LOOK: Duration = Duration::from_millis(8);

/// The newest of the pictures `next` gives until `until`, the last one
/// looked for at the very end. `wait` lets the page run until the time it
/// is given.
///
/// The system keeps a few pictures only and drops those of a page that
/// moves on: looked at once per turn, a page drawn a few times a second
/// would show the first pictures of a movement, and stay on them when it
/// ends.
pub fn newest_until<T>(
    until: Instant,
    mut wait: impl FnMut(Instant),
    mut next: impl FnMut() -> Option<T>,
) -> Option<T> {
    let mut newest = None;
    loop {
        let look = until.min(Instant::now() + LOOK);
        wait(look);
        while let Some(picture) = next() {
            // The one before goes back to the system at once.
            newest = Some(picture);
        }
        if look >= until {
            return newest;
        }
    }
}

/// Opens the page of an opening, or says why not.
pub type OpenPage<'a> = dyn FnMut(&Opening) -> Result<Box<dyn PageView>, HostProblem> + 'a;

/// Draw the page the app asks for on `input`, its pictures sent on
/// `output`, until the app closes the pipe or the page ends.
///
/// # Errors
///
/// The pipe failed, or the app said something else than the protocol.
pub fn serve(
    input: impl Read + Send + 'static,
    mut output: impl Write,
    open: &mut OpenPage<'_>,
) -> Result<(), ProtocolError> {
    let (sender, messages) = mpsc::channel();
    // Ends with the pipe, or with the process.
    thread::Builder::new()
        .name("page-input".to_owned())
        .spawn(move || {
            let mut input = input;
            while let Ok(Some(message)) = ToHost::read(&mut input) {
                if sender.send(message).is_err() {
                    break;
                }
            }
        })?;
    FromHost::Ready.write(&mut output)?;
    let opening = match messages.recv_timeout(FIRST_MESSAGE) {
        Ok(ToHost::Open(opening)) => opening,
        Ok(ToHost::Reload) | Err(RecvTimeoutError::Timeout) => {
            return Err(ProtocolError::Malformed)
        }
        Err(RecvTimeoutError::Disconnected) => return Ok(()),
    };
    let mut page = match open(&opening) {
        Ok(page) => page,
        Err(problem) => {
            FromHost::Problem(problem).write(&mut output)?;
            return Ok(());
        }
    };
    let interval = Duration::from_secs(1) / opening.fps.max(1);
    let mut rows = Vec::new();
    let mut news = Vec::new();
    // A page that did not load is not shown; the picture it painted is
    // sent if it loads after all.
    let mut loaded = true;
    let mut unsent = false;
    let mut spoke = Instant::now();
    let mut slot = Instant::now();
    loop {
        loop {
            match messages.try_recv() {
                Ok(ToHost::Reload) => page.reload(),
                Ok(ToHost::Open(_)) => return Err(ProtocolError::Malformed),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        slot = (slot + interval).max(Instant::now());
        unsent |= page.turn(slot, &mut rows, &mut news);
        let mut said = !news.is_empty();
        for news in news.drain(..) {
            match news {
                PageNews::Loaded => {
                    loaded = true;
                    FromHost::Loaded.write(&mut output)?;
                }
                PageNews::Problem(problem) => {
                    loaded = false;
                    FromHost::Problem(problem).write(&mut output)?;
                    if problem != HostProblem::NotLoaded {
                        return Ok(());
                    }
                }
                PageNews::Ended => return Ok(()),
            }
        }
        if unsent && loaded {
            FromHost::write_picture(&mut output, &rows)?;
            unsent = false;
            said = true;
        }
        if said {
            spoke = Instant::now();
        } else if spoke.elapsed() >= ALIVE_EVERY {
            FromHost::Alive.write(&mut output)?;
            spoke = Instant::now();
        }
    }
}

/// Turn premultiplied BGRA, as the system composes, into the straight
/// BGRA the scenes draw.
pub fn straighten(rows: &mut [u8]) {
    for pixel in rows.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        match alpha {
            255 => {}
            0 => pixel.fill(0),
            _ => {
                for channel in &mut pixel[..3] {
                    // At most 255 * 255 + 127, which fits.
                    let straight = (u16::from(*channel) * 255 + alpha / 2) / alpha;
                    *channel = u8::try_from(straight).unwrap_or(u8::MAX);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use openrecord_application::ports::browser_page::BrowserPage;

    use super::*;

    fn opening() -> Opening {
        Opening {
            page: BrowserPage::Address("https://overlay.example/".into()),
            width: 16,
            height: 16,
            fps: 1000,
            css: String::new(),
            profile: String::new(),
        }
    }

    /// What a page says and paints in one turn.
    type Turn = (Vec<PageNews>, Option<[u8; 4]>);

    /// A page that plays one [`Turn`] after the other, then ends.
    struct Script(std::vec::IntoIter<Turn>);

    impl PageView for Script {
        fn turn(&mut self, _: Instant, rows: &mut Vec<u8>, news: &mut Vec<PageNews>) -> bool {
            let Some((said, picture)) = self.0.next() else {
                news.push(PageNews::Ended);
                return false;
            };
            news.extend(said);
            if let Some(picture) = picture {
                rows.clear();
                rows.extend(picture);
            }
            picture.is_some()
        }

        fn reload(&mut self) {
            panic!("no reload was asked");
        }
    }

    /// The app's end, kept open: gives what was written, then waits.
    struct Pipe(io::Cursor<Vec<u8>>, mpsc::Receiver<()>);

    impl Read for Pipe {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            match self.0.read(buffer)? {
                0 => {
                    let _ = self.1.recv();
                    Ok(0)
                }
                read => Ok(read),
            }
        }
    }

    /// Everything the process said, each message in a few words.
    fn messages(mut output: &[u8]) -> Vec<String> {
        let mut told = Vec::new();
        while let Some(message) = FromHost::read(&mut output, 4).unwrap() {
            told.push(match message {
                FromHost::Picture(rows) => format!("Picture {rows:?}"),
                other => format!("{other:?}"),
            });
        }
        told
    }

    #[test]
    fn a_page_that_does_not_load_shows_nothing_until_it_does() {
        let turns: Vec<Turn> = vec![
            (vec![], Some([1, 1, 1, 1])),
            (vec![PageNews::Problem(HostProblem::NotLoaded)], None),
            (vec![], Some([2, 2, 2, 2])),
            (vec![], None),
            (vec![PageNews::Loaded], None),
        ];
        let mut asked = Vec::new();
        ToHost::Open(opening()).write(&mut asked).unwrap();
        let (_open, closed) = mpsc::channel();
        let mut output = Vec::new();
        let mut script = Some(Script(turns.into_iter()));
        serve(
            Pipe(io::Cursor::new(asked), closed),
            &mut output,
            &mut |given| {
                assert_eq!(*given, opening());
                Ok(Box::new(script.take().unwrap()))
            },
        )
        .unwrap();
        assert_eq!(
            messages(&output),
            [
                "Ready",
                "Picture [1, 1, 1, 1]",
                "Problem(NotLoaded)",
                "Loaded",
                "Picture [2, 2, 2, 2]",
            ]
        );
    }

    #[test]
    fn a_process_that_cannot_open_says_why_and_ends() {
        let mut asked = Vec::new();
        ToHost::Open(opening()).write(&mut asked).unwrap();
        let (_open, closed) = mpsc::channel();
        let mut output = Vec::new();
        serve(
            Pipe(io::Cursor::new(asked), closed),
            &mut output,
            &mut |_| Err(HostProblem::RuntimeMissing),
        )
        .unwrap();
        assert_eq!(messages(&output), ["Ready", "Problem(RuntimeMissing)"]);
    }

    #[test]
    fn the_app_closing_the_pipe_ends_it_and_nonsense_is_refused() {
        let mut never =
            |_: &Opening| -> Result<Box<dyn PageView>, HostProblem> { panic!("nothing was asked") };
        assert!(serve(io::empty(), io::sink(), &mut never).is_ok());
        let mut asked = Vec::new();
        ToHost::Reload.write(&mut asked).unwrap();
        assert!(serve(io::Cursor::new(asked), io::sink(), &mut never).is_err());
    }

    #[test]
    fn a_page_drawn_slowly_shows_the_end_of_a_movement() {
        // As the system keeps them: two at most, a later one is dropped.
        let kept = std::cell::RefCell::new(std::collections::VecDeque::new());
        let painted = std::cell::Cell::new(0);
        let newest = newest_until(
            Instant::now() + LOOK * 10,
            |until| {
                let asked = until.saturating_duration_since(Instant::now());
                thread::sleep(asked);
                // The movement: a picture each time as long as a look, six
                // in all, then the page is still.
                for _ in 0..asked.as_nanos().div_ceil(LOOK.as_nanos()).max(1) {
                    if painted.get() < 6 {
                        painted.set(painted.get() + 1);
                        if kept.borrow().len() < 2 {
                            kept.borrow_mut().push_back(painted.get());
                        }
                    }
                }
            },
            || kept.borrow_mut().pop_front(),
        );
        // However late the thread ran, nothing painted was left behind.
        assert!(painted.get() > 0);
        assert_eq!(newest, Some(painted.get()));
        assert_eq!(
            newest_until(Instant::now(), |_| (), || None::<u32>),
            None,
            "a still page has no picture"
        );
    }

    #[test]
    fn premultiplied_colours_become_straight() {
        let mut rows = [
            10, 20, 30, 255, // opaque: unchanged
            7, 7, 7, 0, // clear: no colour left
            64, 128, 0, 128, // half
            200, 0, 0, 100, // more than its alpha: held at the top
        ];
        straighten(&mut rows);
        assert_eq!(
            rows,
            [10, 20, 30, 255, 0, 0, 0, 0, 128, 255, 0, 128, 255, 0, 0, 100]
        );
    }
}
