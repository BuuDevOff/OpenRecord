//! Browsing the plugin registry in the Marketplace tab (TASK.md 11.9,
//! ADR-0320): what the tab holds of the last signed list accepted and of
//! the shop window (ADR-0453), and what its buttons do. The pages are
//! drawn by `discover.rs`, `details.rs` and `mine.rs`.
//!
//! Opening the tab reads what is in memory and which plugins are
//! installed; it connects to nothing. The list is read from the registry
//! when the user presses the button that says so. Installing downloads the
//! package, then hands its folder to Settings > Plugins, which checks it,
//! shows who made it and what it asks for, and installs it only when the
//! user allows it (ADR-0290). What the list last read says of the plugins
//! installed comes first (`news.rs`, ADR-0346).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    prelude::*, AnyElement, App, Context, Div, Entity, FocusHandle, Role, SharedString, Stateful,
    Subscription, Window,
};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginHostError};
use openrecord_application::ports::plugin_registry::{
    AddedPlugin, PluginCategory, PluginRegistryError, PluginRegistryPort, RegistryListing,
    RegistryShelf,
};
use openrecord_application::ports::plugin_showcase::{PluginShowcasePort, Showcase};
use openrecord_application::services::plugin_news::{news, RegistryNews};
use openrecord_application::services::plugin_shelf::Standing;
use openrecord_domain::plugin::PluginId;

use super::look::{Focuses, Look};
use super::mine::Added;
use super::pictures::Pictures;
use super::strip::Strip;
use super::{MarketplaceEvent, MarketplaceView};
use crate::components::{segmented, OnChange, TextInput, TextInputEvent};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;

/// Longest search, in bytes.
const QUERY_MAX_BYTES: usize = 80;
/// Most plugins drawn at once; the rest are counted, and found by a
/// narrower search.
pub(super) const MOST_SHOWN: usize = 60;

/// The pages of the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    /// What the registry offers.
    Discover,
    /// The plugins of this computer.
    Mine,
}

/// What is under way.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Task {
    /// The list is being read from the registry.
    Refreshing,
    /// The package of this plugin is being downloaded.
    Downloading(String),
}

/// What the tab holds of the registry between frames.
pub(in crate::views) struct RegistryBrowser {
    registry: Arc<dyn PluginRegistryPort>,
    /// The search field.
    pub(in crate::views) field: Entity<TextInput>,
    _events: Subscription,
    /// The language the field is named in.
    language: Language,
    /// The category shown; `None` for all.
    pub(super) category: Option<PluginCategory>,
    category_focus: FocusHandle,
    /// The page shown.
    pub(super) page: Page,
    /// The plugin whose own page is open over it.
    pub(super) opened: Option<PluginId>,
    /// The card under the pointer.
    pub(super) near: Option<SharedString>,
    pub(super) focuses: Focuses,
    /// Where each row of cards is.
    strips: RefCell<HashMap<SharedString, Strip>>,
    pub(super) showcase_port: Option<Arc<dyn PluginShowcasePort>>,
    /// The shop window last read.
    pub(super) showcase: Option<Arc<Showcase>>,
    pub(super) pictures: Pictures,
    /// The last list accepted.
    pub(super) shelf: Option<Arc<RegistryShelf>>,
    pub(super) installed: Vec<InstalledPlugin>,
    /// What the last list says of the plugins installed.
    pub(super) news: Option<RegistryNews>,
    task: Option<Task>,
    failed: Option<Failure>,
    /// The plugins the user added themself.
    pub(super) added: Added,
}

/// What did not work last.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Failure {
    /// The registry did not answer as asked.
    Registry(PluginRegistryError),
    /// The package of a plugin the user added, by its name.
    Added(String),
}

impl std::fmt::Debug for RegistryBrowser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegistryBrowser")
            .field("category", &self.category)
            .field("task", &self.task)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl RegistryBrowser {
    /// Browsing over the services' registry; `None` without one. Reads
    /// nothing.
    pub(super) fn new(cx: &mut Context<'_, MarketplaceView>) -> Option<Self> {
        let registry = cx.try_global::<UiServices>()?.plugin_registry.clone()?;
        let language = locale::language(cx);
        let label = text(Key::MarketplaceSearch, language);
        let field = cx.new(|cx| TextInput::plain(label, label, QUERY_MAX_BYTES, cx));
        let events = cx.subscribe(&field, |_, field, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Cancelled) {
                field.update(cx, |field, cx| field.set_text("", cx));
            }
            cx.notify();
        });
        Some(Self {
            registry,
            field,
            _events: events,
            language,
            category: None,
            category_focus: cx.focus_handle().tab_stop(true),
            page: Page::Discover,
            opened: None,
            near: None,
            focuses: Focuses::default(),
            strips: RefCell::default(),
            showcase_port: cx.try_global::<UiServices>()?.plugin_showcase.clone(),
            showcase: None,
            pictures: Pictures::default(),
            shelf: None,
            installed: Vec::new(),
            news: None,
            task: None,
            failed: None,
            added: Added::new(cx),
        })
    }
}

/// Why the registry did not answer, in `language`.
pub(in crate::views) fn why(error: PluginRegistryError, language: Language) -> &'static str {
    let key = match error {
        PluginRegistryError::Offline => Key::MarketplaceWhyOffline,
        PluginRegistryError::NotSetUp => Key::MarketplaceWhyNotSetUp,
        PluginRegistryError::Untrusted => Key::MarketplaceWhyUntrusted,
        PluginRegistryError::Unreadable => Key::MarketplaceWhyUnreadable,
        PluginRegistryError::NewerFormat => Key::MarketplaceWhyNewer,
        PluginRegistryError::OutOfDate => Key::MarketplaceWhyOutOfDate,
        PluginRegistryError::NotOffered => Key::MarketplaceWhyNotOffered,
        PluginRegistryError::Storage => Key::MarketplaceWhyStorage,
    };
    text(key, language)
}

/// The name of `category` in `language`.
pub(super) fn category_name(category: PluginCategory, language: Language) -> &'static str {
    let key = match category {
        PluginCategory::Source => Key::MarketplaceSources,
        PluginCategory::AudioEffect => Key::MarketplaceAudioEffects,
        PluginCategory::Widget => Key::MarketplaceWidgets,
        PluginCategory::Destination => Key::MarketplaceDestinations,
        PluginCategory::Theme => Key::MarketplaceThemes,
    };
    text(key, language)
}

/// What a row's button says, in the row and to a screen reader; `None`
/// for a plugin installed already.
pub(super) fn action(
    listing: &RegistryListing,
    standing: Standing,
    language: Language,
) -> Option<(String, String)> {
    let version = listing.version.to_string();
    let named = [("name", listing.name.as_str()), ("version", &version)];
    match standing {
        Standing::New => Some((
            text(Key::MarketplaceInstall, language).to_owned(),
            fill(Key::MarketplaceInstallName, language, &named),
        )),
        Standing::Update { from } => {
            let from = from.to_string();
            Some((
                fill(
                    Key::MarketplaceUpdate,
                    language,
                    &[("version", version.as_str())],
                ),
                fill(
                    Key::MarketplaceUpdateName,
                    language,
                    &[named[0], named[1], ("from", &from)],
                ),
            ))
        }
        Standing::Installed => None,
    }
}

impl MarketplaceView {
    /// The tab is being shown: read the last list accepted, from memory,
    /// and which plugins are installed. Connects to nothing.
    pub(in crate::views) fn shown(&mut self, cx: &mut Context<'_, Self>) {
        let Some(browse) = &mut self.browse else {
            return;
        };
        browse.shelf = browse.registry.shelf().map(Arc::new);
        let registry = Arc::clone(&browse.registry);
        self.read_added(cx);
        self.read_showcase(cx);
        cx.notify();
        let Some(catalog) = cx.global::<UiServices>().plugins.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let installed = cx
                .background_executor()
                .spawn(async move {
                    let installed = catalog.installed()?;
                    let said = news(&*registry, &installed);
                    Ok::<_, PluginHostError>((installed, said))
                })
                .await;
            this.update(cx, |view, cx| {
                if let (Some(browse), Ok((installed, said))) = (&mut view.browse, installed) {
                    browse.installed = installed;
                    browse.news = said;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Read the shop window kept on the disk.
    fn read_showcase(&self, cx: &Context<'_, Self>) {
        let port = self
            .browse
            .as_ref()
            .and_then(|browse| browse.showcase_port.clone());
        let Some(port) = port else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let showcase = cx
                .background_executor()
                .spawn(async move { port.showcase() })
                .await;
            this.update(cx, |view, cx| {
                if let Some(browse) = &mut view.browse {
                    browse.showcase = showcase.map(Arc::new);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The tab is left: its pictures are given back.
    pub(in crate::views) fn leave(&mut self, cx: &mut Context<'_, Self>) {
        self.want_pictures(Vec::new(), cx);
        if let Some(browse) = &mut self.browse {
            browse.near = None;
        }
    }

    /// Show the page of `plugin`.
    pub(in crate::views) fn open(&mut self, plugin: PluginId, cx: &mut Context<'_, Self>) {
        self.turn_to(None, Some(plugin), cx);
    }

    /// Whether the page of `plugin` is open.
    #[cfg(test)]
    pub(in crate::views) fn shows(&self, plugin: &PluginId) -> bool {
        self.browse
            .as_ref()
            .is_some_and(|browse| browse.opened.as_ref() == Some(plugin))
    }

    /// Leave the page of a plugin for the one it was opened from.
    pub(super) fn close_page(&mut self, cx: &mut Context<'_, Self>) {
        self.turn_to(None, None, cx);
    }

    /// Show `page`, or the same one, with the page of `opened` over it.
    pub(super) fn turn_to(
        &mut self,
        page: Option<Page>,
        opened: Option<PluginId>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(browse) = &mut self.browse else {
            return;
        };
        browse.page = page.unwrap_or(browse.page);
        // Back where the page was left.
        if opened.is_some() && browse.opened.is_none() {
            self.kept = self.scroll.offset();
        }
        let back = browse.opened.is_some() && opened.is_none() && page.is_none();
        browse.opened = opened;
        browse.near = None;
        let to = if back {
            self.kept
        } else {
            gpui::Point::default()
        };
        self.scroll.set_offset(to);
        cx.notify();
    }

    /// Run `work` on the background executor as `task`, nothing else
    /// starting meanwhile, then `done` with what it gave.
    fn ask_registry<T: Send + 'static>(
        &mut self,
        task: Task,
        work: impl FnOnce(&dyn PluginRegistryPort) -> Result<T, PluginRegistryError> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<'_, Self>) + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(browse) = self.browse.as_mut().filter(|browse| browse.task.is_none()) else {
            return;
        };
        browse.task = Some(task);
        browse.failed = None;
        cx.notify();
        let registry = Arc::clone(&browse.registry);
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { work(&*registry) })
                .await;
            this.update(cx, |view, cx| {
                if let Some(browse) = &mut view.browse {
                    browse.task = None;
                    browse.failed = answer.as_ref().err().copied().map(Failure::Registry);
                }
                if let Ok(answer) = answer {
                    done(view, answer, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Read the list from the registry again, at the user's press.
    pub(super) fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        let showcase = self
            .browse
            .as_ref()
            .and_then(|browse| browse.showcase_port.clone());
        self.ask_registry(
            Task::Refreshing,
            move |registry| {
                let withdrawn = registry.refresh()?;
                // The list does without its pictures: they come another time.
                if let Some(showcase) = showcase {
                    let _ = showcase.refresh();
                }
                Ok(withdrawn)
            },
            // The plugins it withdrew were turned off: read them again.
            |view, _, cx| view.shown(cx),
            cx,
        );
    }

    /// Download the package of `listing`, then have it reviewed.
    pub(super) fn get(&mut self, listing: &RegistryListing, cx: &mut Context<'_, Self>) {
        let (id, version) = (listing.id.clone(), listing.version);
        self.ask_registry(
            Task::Downloading(listing.name.clone()),
            move |registry| registry.download(&id, version),
            |_, package: PathBuf, cx| cx.emit(MarketplaceEvent::Review(package)),
            cx,
        );
    }

    /// Take the package of `plugin`, which the user added, then have it
    /// reviewed.
    pub(super) fn get_added(&mut self, plugin: &AddedPlugin, cx: &mut Context<'_, Self>) {
        let Some(browse) = self.browse.as_mut().filter(|browse| browse.task.is_none()) else {
            return;
        };
        let Some(port) = browse.added.port.clone() else {
            return;
        };
        let (id, name) = (plugin.id.clone(), plugin.name.clone());
        browse.task = Some(Task::Downloading(name.clone()));
        browse.failed = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let package = cx
                .background_executor()
                .spawn(async move { port.package(&id) })
                .await;
            this.update(cx, |view, cx| {
                if let Some(browse) = &mut view.browse {
                    browse.task = None;
                    browse.failed = package.is_err().then_some(Failure::Added(name));
                }
                if let Ok(package) = package {
                    cx.emit(MarketplaceEvent::Review(package));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The choice of a category, or of all of them.
    pub(super) fn category_bar(
        browsing: &RegistryBrowser,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let say = |key| text(key, language);
        let this = cx.entity().downgrade();
        let options: Vec<SharedString> = std::iter::once(say(Key::MarketplaceAll))
            .chain(
                PluginCategory::ALL
                    .into_iter()
                    .map(|category| category_name(category, language)),
            )
            .map(SharedString::from)
            .collect();
        let selected = browsing.category.map_or(0, |shown| {
            PluginCategory::ALL
                .iter()
                .position(|category| *category == shown)
                .map_or(0, |index| index + 1)
        });
        let on_category: OnChange<usize> = Rc::new(move |index: usize, _, cx: &mut App| {
            let _ = this.update(cx, |view, cx| {
                if let Some(browse) = &mut view.browse {
                    browse.category = index
                        .checked_sub(1)
                        .and_then(|index| PluginCategory::ALL.get(index).copied());
                    cx.notify();
                }
            });
        });
        let ringed = window.last_input_was_keyboard() && browsing.category_focus.is_focused(window);
        segmented(
            "marketplace-category",
            &options,
            selected,
            &browsing.category_focus,
            ringed,
            palette,
            &on_category,
        )
        .aria_label(say(Key::MarketplaceCategory))
        .flex_wrap()
        .into_any_element()
    }
}

/// What the panel says of the work under way, or of how the last one
/// failed.
pub(super) struct Said {
    words: String,
    failed: bool,
}

impl Said {
    pub(super) fn draw(self, palette: &Palette) -> Stateful<Div> {
        let color = if self.failed {
            palette.error_text
        } else {
            palette.text_muted
        };
        let role = if self.failed {
            Role::Alert
        } else {
            Role::Status
        };
        let words = SharedString::from(self.words);
        let said = Look::line(words.clone(), color)
            .id("marketplace-status")
            .role(role)
            .aria_label(words);
        #[cfg(test)]
        let said = said.debug_selector(|| "marketplace-status".to_owned());
        said
    }
}

impl RegistryBrowser {
    /// Where the row called `id` is.
    pub(super) fn strip(&self, id: &SharedString) -> Strip {
        self.strips
            .borrow_mut()
            .entry(id.clone())
            .or_default()
            .clone()
    }

    /// Name the field in `language`.
    pub(super) fn speak(&mut self, language: Language, cx: &mut App) {
        if self.language != language {
            self.language = language;
            let label = text(Key::MarketplaceSearch, language);
            self.field
                .update(cx, |field, cx| field.set_labels(label, label, cx));
        }
    }

    /// Whether something is under way: nothing else starts.
    pub(super) const fn is_busy(&self) -> bool {
        self.task.is_some()
    }

    pub(super) fn status(&self, language: Language) -> Option<Said> {
        match (&self.task, &self.failed) {
            (Some(Task::Refreshing), _) => Some(Said {
                words: text(Key::MarketplaceReading, language).to_owned(),
                failed: false,
            }),
            (Some(Task::Downloading(name)), _) => Some(Said {
                words: fill(Key::MarketplaceDownloading, language, &[("name", name)]),
                failed: false,
            }),
            (None, Some(Failure::Registry(error))) => Some(Said {
                words: why(*error, language).to_owned(),
                failed: true,
            }),
            (None, Some(Failure::Added(name))) => Some(Said {
                words: fill(Key::MarketplaceAddedFailed, language, &[("name", name)]),
                failed: true,
            }),
            (None, None) => None,
        }
    }
}
