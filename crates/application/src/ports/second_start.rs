//! Another start of Open Record while this one runs (ADR-0314).
//!
//! Open Record runs once per user: a second start asks the first to bring
//! its window forward and quits. The composition root's instance guard
//! posts each of those as a [`SecondStart`] through a [`SecondStartSender`];
//! the window takes the [`SecondStarts`] once and answers each when it did
//! what was asked. The second start waits for that answer, so an
//! application that hangs, and never answers, does not keep the user out.
//!
//! No adapter type crosses this port: the answer is a closure of the
//! guard's.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use futures::channel::mpsc;
use futures::StreamExt;

/// The most second starts waiting for the window; the guard hands them
/// over one at a time, so more only wait when the window hangs.
const WAITING: usize = 4;

/// One more start of Open Record, which waits to be told that this one
/// took over.
pub struct SecondStart {
    safe_mode: bool,
    answer: Box<dyn FnOnce() + Send>,
}

impl std::fmt::Debug for SecondStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecondStart")
            .field("safe_mode", &self.safe_mode)
            .finish_non_exhaustive()
    }
}

impl SecondStart {
    /// A start that asked for safe mode, or not, told through `answer`.
    pub fn new(safe_mode: bool, answer: impl FnOnce() + Send + 'static) -> Self {
        Self {
            safe_mode,
            answer: Box::new(answer),
        }
    }

    /// Whether it was started with `--safe-mode`, which the application
    /// that already runs cannot turn into.
    #[must_use]
    pub fn asked_for_safe_mode(&self) -> bool {
        self.safe_mode
    }

    /// Tell the second start that the window came forward: it quits.
    pub fn answer(self) {
        (self.answer)();
    }
}

/// Where the instance guard posts the second starts.
#[derive(Debug, Clone)]
pub struct SecondStartSender {
    sender: Arc<Mutex<mpsc::Sender<SecondStart>>>,
    taken: Arc<AtomicBool>,
}

impl SecondStartSender {
    /// Post `start`; dropped, so never answered, when the window is gone
    /// or left several unanswered.
    pub fn post(&self, start: SecondStart) {
        let mut sender = self.sender.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = sender.try_send(start);
    }

    /// Whether the window took the second starts and is to answer them.
    /// Until then the application is still starting.
    #[must_use]
    pub fn is_taken(&self) -> bool {
        self.taken.load(Ordering::Acquire)
    }
}

/// The second starts, for the window to take once.
#[derive(Debug)]
pub struct SecondStarts {
    receiver: Mutex<Option<mpsc::Receiver<SecondStart>>>,
    taken: Arc<AtomicBool>,
}

impl SecondStarts {
    /// The second starts and where they are posted.
    #[must_use]
    pub fn channel() -> (SecondStartSender, Self) {
        let (sender, receiver) = mpsc::channel(WAITING);
        let taken = Arc::new(AtomicBool::new(false));
        (
            SecondStartSender {
                sender: Arc::new(Mutex::new(sender)),
                taken: Arc::clone(&taken),
            },
            Self {
                receiver: Mutex::new(Some(receiver)),
                taken,
            },
        )
    }

    /// The second starts to answer, those posted before included. `None`
    /// once they were taken.
    #[must_use]
    pub fn take(&self) -> Option<SecondStartQueue> {
        let receiver = self
            .receiver
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()?;
        self.taken.store(true, Ordering::Release);
        Some(SecondStartQueue(receiver))
    }
}

/// The second starts, in the order they came.
#[derive(Debug)]
pub struct SecondStartQueue(mpsc::Receiver<SecondStart>);

impl SecondStartQueue {
    /// Wait for the next second start, without polling. `None` once the
    /// guard is gone.
    pub async fn next(&mut self) -> Option<SecondStart> {
        self.0.next().await
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;

    use super::*;

    #[test]
    fn a_second_start_waits_for_the_window_and_is_answered_by_it() {
        let (sender, starts) = SecondStarts::channel();
        assert!(!sender.is_taken());
        let answers = Arc::new(Mutex::new(Vec::new()));
        for (number, safe_mode) in [false, true].into_iter().enumerate() {
            let answers = Arc::clone(&answers);
            sender.post(SecondStart::new(safe_mode, move || {
                answers.lock().unwrap().push(number);
            }));
        }

        // Taken after they came: none is lost.
        let mut queue = starts.take().expect("not taken yet");
        assert!(sender.is_taken());
        assert!(starts.take().is_none(), "one window answers");
        let first = block_on(queue.next()).expect("the first");
        assert!(!first.asked_for_safe_mode());
        assert_eq!(*answers.lock().unwrap(), [], "not before it is answered");
        first.answer();
        let second = block_on(queue.next()).expect("the second");
        assert!(second.asked_for_safe_mode());
        second.answer();
        assert_eq!(*answers.lock().unwrap(), [0, 1]);

        drop(sender);
        assert!(block_on(queue.next()).is_none(), "the guard is gone");
    }

    #[test]
    fn starts_nobody_answers_do_not_pile_up() {
        let (sender, _starts) = SecondStarts::channel();
        let kept = Arc::new(());
        for _ in 0..100 {
            let kept = Arc::clone(&kept);
            sender.post(SecondStart::new(false, move || drop(kept)));
        }
        assert!(
            Arc::strong_count(&kept) <= WAITING + 2,
            "one more per sender"
        );
    }
}
