//! The system's file dialogs, the one way the views choose a path
//! (`TASK.md` 3.3, ADR-0206).
//!
//! [`pick_paths`] asks for files or folders to open and [`pick_new_path`]
//! for where to save one. Both answer with a [`Picked`]: what the user
//! chose, that they cancelled (or the dialog went away with its window),
//! or that the dialog did not open (on Linux, without a desktop portal).
//! The views no longer read GPUI's nested results themselves.
//!
//! The dialogs are GPUI's path prompts, so GPUI's test platform answers
//! them in headless tests as before. A test that wants to see what was
//! asked, or to answer at once, installs a [`FakeFileDialogs`] instead.
//! Paths are never logged.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use gpui::{App, PathPromptOptions, SharedString};

/// What a file dialog gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Picked<T> {
    /// The user chose this.
    Chosen(T),
    /// The user cancelled, chose nothing, or the dialog went away with
    /// its window.
    Cancelled,
    /// The dialog did not open. Its error is not kept: it may hold a
    /// path.
    Failed,
}

impl<T> Picked<T> {
    /// What was chosen, if anything.
    #[cfg(test)]
    pub(crate) fn chosen(self) -> Option<T> {
        match self {
            Self::Chosen(value) => Some(value),
            Self::Cancelled | Self::Failed => None,
        }
    }
}

impl Picked<Vec<PathBuf>> {
    /// The first path chosen: for a dialog that allows one.
    pub(crate) fn first(self) -> Picked<PathBuf> {
        match self {
            Self::Chosen(paths) => paths
                .into_iter()
                .next()
                .map_or(Picked::Cancelled, Picked::Chosen),
            Self::Cancelled => Picked::Cancelled,
            Self::Failed => Picked::Failed,
        }
    }
}

/// What an Open dialog asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenRequest {
    /// Whether files can be chosen.
    pub files: bool,
    /// Whether folders can be chosen.
    pub directories: bool,
    /// Whether more than one can be chosen.
    pub multiple: bool,
    /// The dialog's confirm button, such as "Import"; the system's own
    /// when `None`.
    pub prompt: Option<SharedString>,
}

impl OpenRequest {
    /// One file, confirmed with `prompt`.
    pub(crate) fn file(prompt: impl Into<SharedString>) -> Self {
        Self {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        }
    }

    /// One folder, confirmed with `prompt`.
    pub(crate) fn folder(prompt: impl Into<SharedString>) -> Self {
        Self {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        }
    }

    /// Several files at once, confirmed with `prompt`.
    pub(crate) fn files(prompt: impl Into<SharedString>) -> Self {
        Self {
            multiple: true,
            ..Self::file(prompt)
        }
    }
}

/// What a Save dialog asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SaveRequest {
    /// The folder it opens in; empty lets the system pick its own.
    pub directory: PathBuf,
    /// The file name it offers.
    pub suggested_name: Option<String>,
}

/// The answer of a dialog, once the user closes it.
pub(crate) type Answer<T> = Pin<Box<dyn Future<Output = Picked<T>>>>;

/// Where the views' file dialogs go: GPUI's path prompts unless a test
/// installed [`FakeFileDialogs`] as the global.
pub(crate) trait FileDialogs: 'static {
    /// Show an Open dialog.
    fn open(&self, request: OpenRequest, cx: &App) -> Answer<Vec<PathBuf>>;

    /// Show a Save dialog.
    fn save(&self, request: SaveRequest, cx: &App) -> Answer<PathBuf>;
}

/// The dialogs a test installed in place of the system's.
pub(crate) struct DialogsGlobal(pub std::rc::Rc<dyn FileDialogs>);

impl gpui::Global for DialogsGlobal {}

/// The system's dialogs, through GPUI.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SystemFileDialogs;

impl FileDialogs for SystemFileDialogs {
    fn open(&self, request: OpenRequest, cx: &App) -> Answer<Vec<PathBuf>> {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: request.files,
            directories: request.directories,
            multiple: request.multiple,
            prompt: request.prompt,
        });
        Box::pin(async move {
            match receiver.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => Picked::Chosen(paths),
                Ok(Ok(_)) | Err(_) => Picked::Cancelled,
                Ok(Err(_)) => Picked::Failed,
            }
        })
    }

    fn save(&self, request: SaveRequest, cx: &App) -> Answer<PathBuf> {
        let receiver =
            cx.prompt_for_new_path(&request.directory, request.suggested_name.as_deref());
        Box::pin(async move {
            match receiver.await {
                Ok(Ok(Some(path))) => Picked::Chosen(path),
                Ok(Ok(None)) | Err(_) => Picked::Cancelled,
                Ok(Err(_)) => Picked::Failed,
            }
        })
    }
}

/// Show an Open dialog for `request`; await the answer in a task.
pub(crate) fn pick_paths(request: OpenRequest, cx: &App) -> Answer<Vec<PathBuf>> {
    match cx.try_global::<DialogsGlobal>() {
        Some(dialogs) => dialogs.0.open(request, cx),
        None => SystemFileDialogs.open(request, cx),
    }
}

/// Show an Open dialog for one file or folder; await the answer in a
/// task.
pub(crate) fn pick_path(request: OpenRequest, cx: &App) -> Answer<PathBuf> {
    let answer = pick_paths(request, cx);
    Box::pin(async move { answer.await.first() })
}

/// Show a Save dialog opening in `directory` (empty: the system's choice)
/// with `suggested_name`; await the answer in a task.
pub(crate) fn pick_new_path(
    directory: &Path,
    suggested_name: Option<&str>,
    cx: &App,
) -> Answer<PathBuf> {
    let request = SaveRequest {
        directory: directory.to_path_buf(),
        suggested_name: suggested_name.map(str::to_owned),
    };
    match cx.try_global::<DialogsGlobal>() {
        Some(dialogs) => dialogs.0.save(request, cx),
        None => SystemFileDialogs.save(request, cx),
    }
}

/// Dialogs that answer at once with what the test queued, and keep what
/// they were asked.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct FakeFileDialogs {
    opened: std::cell::RefCell<Vec<OpenRequest>>,
    saved: std::cell::RefCell<Vec<SaveRequest>>,
    open_answers: std::cell::RefCell<std::collections::VecDeque<Picked<Vec<PathBuf>>>>,
    save_answers: std::cell::RefCell<std::collections::VecDeque<Picked<PathBuf>>>,
}

#[cfg(test)]
impl FakeFileDialogs {
    /// Install fresh fake dialogs as the views' dialogs, and return them.
    pub(crate) fn install(cx: &mut App) -> std::rc::Rc<Self> {
        let fake = std::rc::Rc::new(Self::default());
        cx.set_global(DialogsGlobal(fake.clone()));
        fake
    }

    /// The next Open dialog answers `answer`; without one queued it
    /// answers [`Picked::Cancelled`].
    pub(crate) fn answer_open(&self, answer: Picked<Vec<PathBuf>>) {
        self.open_answers.borrow_mut().push_back(answer);
    }

    /// The next Save dialog answers `answer`; without one queued it
    /// answers [`Picked::Cancelled`].
    pub(crate) fn answer_save(&self, answer: Picked<PathBuf>) {
        self.save_answers.borrow_mut().push_back(answer);
    }

    /// The Open dialogs asked for, oldest first.
    pub(crate) fn opened(&self) -> Vec<OpenRequest> {
        self.opened.borrow().clone()
    }

    /// The Save dialogs asked for, oldest first.
    pub(crate) fn saved(&self) -> Vec<SaveRequest> {
        self.saved.borrow().clone()
    }
}

#[cfg(test)]
impl FileDialogs for FakeFileDialogs {
    fn open(&self, request: OpenRequest, _: &App) -> Answer<Vec<PathBuf>> {
        self.opened.borrow_mut().push(request);
        let answer = self
            .open_answers
            .borrow_mut()
            .pop_front()
            .unwrap_or(Picked::Cancelled);
        Box::pin(async move { answer })
    }

    fn save(&self, request: SaveRequest, _: &App) -> Answer<PathBuf> {
        self.saved.borrow_mut().push(request);
        let answer = self
            .save_answers
            .borrow_mut()
            .pop_front()
            .unwrap_or(Picked::Cancelled);
        Box::pin(async move { answer })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::TestAppContext;

    use super::*;

    /// Run `ask` in a task and return what it answered.
    fn answer_of<T: 'static>(
        cx: &mut TestAppContext,
        ask: impl FnOnce(&App) -> Answer<T>,
    ) -> Rc<RefCell<Option<Picked<T>>>> {
        let slot = Rc::new(RefCell::new(None));
        let answer = cx.update(|cx| ask(cx));
        let into = Rc::clone(&slot);
        cx.update(|cx| {
            cx.spawn(async move |_| {
                *into.borrow_mut() = Some(answer.await);
            })
            .detach();
        });
        slot
    }

    #[gpui::test]
    fn the_system_open_dialog_answers_with_the_paths_chosen(cx: &mut TestAppContext) {
        let chosen = PathBuf::from("scenes.json");
        let answer = answer_of(cx, |cx| pick_path(OpenRequest::file("Import"), cx));
        assert!(cx.did_prompt_for_paths());
        let picked = chosen.clone();
        cx.simulate_path_prompt_response(move |options| {
            assert!(options.files && !options.directories && !options.multiple);
            assert_eq!(options.prompt.as_ref().map(|p| p.as_ref()), Some("Import"));
            Some(vec![picked])
        });
        cx.run_until_parked();
        assert_eq!(answer.borrow_mut().take(), Some(Picked::Chosen(chosen)));
    }

    #[gpui::test]
    fn a_cancelled_or_empty_open_dialog_is_cancelled(cx: &mut TestAppContext) {
        let answer = answer_of(cx, |cx| pick_paths(OpenRequest::files("Add"), cx));
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        assert_eq!(answer.borrow_mut().take(), Some(Picked::Cancelled));

        let answer = answer_of(cx, |cx| pick_paths(OpenRequest::folder("Choose"), cx));
        cx.simulate_path_prompt_response(|options| {
            assert!(options.directories && !options.files);
            Some(Vec::new())
        });
        cx.run_until_parked();
        assert_eq!(answer.borrow_mut().take(), Some(Picked::Cancelled));
    }

    #[gpui::test]
    fn the_system_save_dialog_answers_with_the_path_chosen(cx: &mut TestAppContext) {
        let answer = answer_of(cx, |cx| {
            pick_new_path(Path::new("exports"), Some("scenes.json"), cx)
        });
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|directory| {
            assert_eq!(directory, Path::new("exports"));
            Some(directory.join("mine.json"))
        });
        cx.run_until_parked();
        assert_eq!(
            answer.borrow_mut().take(),
            Some(Picked::Chosen(PathBuf::from("exports").join("mine.json")))
        );

        let answer = answer_of(cx, |cx| pick_new_path(Path::new(""), None, cx));
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        assert_eq!(answer.borrow_mut().take(), Some(Picked::Cancelled));
    }

    #[gpui::test]
    fn fake_dialogs_answer_at_once_and_keep_what_was_asked(cx: &mut TestAppContext) {
        let fake = cx.update(FakeFileDialogs::install);
        fake.answer_open(Picked::Failed);
        fake.answer_save(Picked::Chosen(PathBuf::from("out.json")));

        let opened = answer_of(cx, |cx| pick_path(OpenRequest::file("Import"), cx));
        let saved = answer_of(cx, |cx| pick_new_path(Path::new(""), Some("a.json"), cx));
        let unqueued = answer_of(cx, |cx| pick_paths(OpenRequest::folder("Choose"), cx));
        cx.run_until_parked();

        assert!(!cx.did_prompt_for_paths(), "the system's dialog stays shut");
        assert!(!cx.did_prompt_for_new_path());
        assert_eq!(opened.borrow_mut().take(), Some(Picked::Failed));
        assert_eq!(
            saved.borrow_mut().take(),
            Some(Picked::Chosen(PathBuf::from("out.json")))
        );
        assert_eq!(unqueued.borrow_mut().take(), Some(Picked::Cancelled));
        assert_eq!(
            fake.opened(),
            vec![OpenRequest::file("Import"), OpenRequest::folder("Choose")]
        );
        assert_eq!(
            fake.saved(),
            vec![SaveRequest {
                directory: PathBuf::new(),
                suggested_name: Some("a.json".to_owned()),
            }]
        );
    }

    #[test]
    fn the_first_path_of_several_is_taken() {
        let two = Picked::Chosen(vec![PathBuf::from("a"), PathBuf::from("b")]);
        assert_eq!(two.first(), Picked::Chosen(PathBuf::from("a")));
        assert_eq!(Picked::Chosen(Vec::new()).first(), Picked::Cancelled);
        assert_eq!(Picked::<Vec<PathBuf>>::Failed.first(), Picked::Failed);
        assert_eq!(Picked::Chosen(1).chosen(), Some(1));
        assert_eq!(Picked::<u8>::Failed.chosen(), None);
    }
}
