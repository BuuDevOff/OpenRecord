//! Browsing the plugin registry in the Marketplace tab (TASK.md 11.9,
//! ADR-0320): a search field, the categories, and the plugins the last
//! signed list accepted offers, each with a button to install or update
//! it.
//!
//! Opening the tab reads what is in memory and which plugins are
//! installed; it connects to nothing. The list is read from the registry
//! when the user presses the button that says so. Installing downloads the
//! package, then hands its folder to Settings > Plugins, which checks it,
//! shows who made it and what it asks for, and installs it only when the
//! user allows it (ADR-0290). What the list last read says of the plugins
//! installed comes first (`news.rs`, ADR-0346).

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, Entity, FocusHandle, FontWeight, Role,
    SharedString, Stateful, Subscription, Window,
};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginHostError};
use openrecord_application::ports::plugin_registry::{
    AddedPlugin, AskedPermission, PluginCategory, PluginRegistryError, PluginRegistryPort,
    RegistryListing, RegistryShelf,
};
use openrecord_application::services::plugin_news::{news, RegistryNews};
use openrecord_application::services::plugin_shelf::{browse, standing, Standing};

use super::added::Added;
use super::{MarketplaceEvent, MarketplaceView, BUTTON_BORDER};
use crate::components::{
    button, focus_ring, glass_panel, section_header, segmented, ButtonKind, OnChange, TextInput,
    TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};
use crate::views::settings::asked_text;

/// Longest search, in bytes.
const QUERY_MAX_BYTES: usize = 80;
/// Most plugins drawn at once; the rest are counted, and found by a
/// narrower search.
const MOST_SHOWN: usize = 60;
/// Widest the list grows, as a Settings page.
pub(super) const MAX_WIDTH: f32 = 720.0;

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
    category: Option<PluginCategory>,
    category_focus: FocusHandle,
    refresh_focus: FocusHandle,
    /// The focus of each row's button, by its place in the list drawn.
    row_focus: Vec<FocusHandle>,
    /// The last list accepted.
    shelf: Option<Arc<RegistryShelf>>,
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
            refresh_focus: cx.focus_handle().tab_stop(true),
            row_focus: Vec::new(),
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
fn category_name(category: PluginCategory, language: Language) -> &'static str {
    let key = match category {
        PluginCategory::Source => Key::MarketplaceSources,
        PluginCategory::AudioEffect => Key::MarketplaceAudioEffects,
        PluginCategory::Widget => Key::MarketplaceWidgets,
        PluginCategory::Destination => Key::MarketplaceDestinations,
        PluginCategory::Theme => Key::MarketplaceThemes,
    };
    text(key, language)
}

/// `words` on a line of its own, in `color`.
pub(super) fn line(words: impl Into<SharedString>, color: gpui::Hsla) -> Div {
    div()
        .text_size(px(font_size::BODY))
        .line_height(px(line_height::BODY))
        .text_color(color)
        .child(words.into())
}

/// What a row's button says, in the row and to a screen reader; `None`
/// for a plugin installed already.
fn action(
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
    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        self.ask_registry(
            Task::Refreshing,
            |registry| registry.refresh(),
            // The plugins it withdrew were turned off: read them again.
            |view, _, cx| view.shown(cx),
            cx,
        );
    }

    /// Download the package of `listing`, then have it reviewed.
    fn get(&mut self, listing: &RegistryListing, cx: &mut Context<'_, Self>) {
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

    /// A button of the panel, ringed while the keyboard is on it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn browse_button(
        id: impl Into<SharedString>,
        label: SharedString,
        name: SharedString,
        kind: ButtonKind,
        disabled: bool,
        focus: &FocusHandle,
        palette: &Palette,
        window: &Window,
    ) -> Stateful<Div> {
        let id: SharedString = id.into();
        let ringed = window.last_input_was_keyboard() && focus.is_focused(window);
        let control = button(id.clone(), label, kind, disabled, palette)
            .aria_label(name)
            .track_focus(focus)
            .when(ringed, |control| {
                control
                    .relative()
                    .child(focus_ring(radius::MD, BUTTON_BORDER, palette))
            });
        #[cfg(test)]
        let control = control.debug_selector(move || id.to_string());
        control
    }

    /// The title, the search field, the button that reads the list and
    /// what is under way.
    fn head(
        browsing: &RegistryBrowser,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Div {
        let say = |key| text(key, language);
        let busy = browsing.task.is_some();
        let refresh_label = say(if browsing.shelf.is_some() {
            Key::MarketplaceRefresh
        } else {
            Key::MarketplaceRead
        });
        let refresh = Self::browse_button(
            "marketplace-refresh",
            refresh_label.into(),
            refresh_label.into(),
            ButtonKind::Secondary,
            busy,
            &browsing.refresh_focus,
            palette,
            window,
        )
        .when(!busy, |refresh| {
            refresh.on_click(cx.listener(|view, _, _, cx| view.refresh(cx)))
        });
        let mut panel = glass_panel(palette)
            .w_full()
            .max_w(px(MAX_WIDTH))
            .gap(px(spacing::M))
            .child(section_header(
                say(Key::MarketplaceBrowseTitle),
                None,
                palette,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::M))
                    .child(div().flex_1().min_w_0().child(browsing.field.clone()))
                    .child(refresh),
            );
        if let Some(said) = browsing.status(language) {
            panel = panel.child(said.draw(palette));
        }
        panel
    }

    /// The choice of a category, or of all of them.
    fn category_bar(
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

    /// The plugins `found` on `shelf`, at most [`MOST_SHOWN`], each with
    /// its button.
    fn list(
        browsing: &RegistryBrowser,
        shelf: &RegistryShelf,
        found: &[usize],
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let say = |key| text(key, language);
        let may_get = browsing.task.is_none() && !shelf.expired;
        let mut list = div()
            .id("marketplace-list")
            .role(Role::List)
            .aria_label(say(Key::MarketplaceBrowseTitle))
            .flex()
            .flex_col()
            .gap(px(spacing::S));
        for (place, index) in found.iter().take(MOST_SHOWN).enumerate() {
            let listing = &shelf.listings[*index];
            let action = action(listing, standing(listing, &browsing.installed), language);
            let control = match action {
                Some((label, name)) => {
                    let wanted = listing.clone();
                    Self::browse_button(
                        format!("marketplace-get-{}", listing.id),
                        label.into(),
                        name.into(),
                        ButtonKind::Primary,
                        !may_get,
                        &browsing.row_focus[place],
                        palette,
                        window,
                    )
                    .when(may_get, |get| {
                        get.on_click(cx.listener(move |view, _, _, cx| view.get(&wanted, cx)))
                    })
                    .into_any_element()
                }
                None => line(say(Key::MarketplaceInstalled), palette.text_muted).into_any_element(),
            };
            list = list.child(listed(listing, control, language, palette));
        }
        list
    }

    /// The registry's plugins; `None` without a registry to browse.
    pub(super) fn browse_panel(
        &mut self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let language = locale::language(cx);
        let browsing = self.browse.as_mut()?;
        if browsing.language != language {
            browsing.language = language;
            let label = text(Key::MarketplaceSearch, language);
            browsing
                .field
                .update(cx, |field, cx| field.set_labels(label, label, cx));
        }
        let say = |key| text(key, language);
        let mut panel = Self::head(browsing, language, palette, window, cx);
        let Some(offered) = browsing.shelf.clone() else {
            return Some(
                panel
                    .child(line(say(Key::MarketplaceNeverRead), palette.text_muted))
                    .into_any_element(),
            );
        };
        panel = panel.children(browsing.news_lines(language, palette));
        panel = panel.child(Self::category_bar(browsing, language, palette, window, cx));
        if offered.expired {
            panel = panel.child(line(say(Key::MarketplaceExpired), palette.text_muted));
        }
        let query = browsing.field.read(cx).text().to_owned();
        let found = browse(&offered.listings, &query, browsing.category);
        if found.is_empty() {
            let key = if offered.listings.is_empty() {
                Key::MarketplaceEmpty
            } else {
                Key::MarketplaceNothingFound
            };
            return Some(
                panel
                    .child(line(say(key), palette.text_muted))
                    .into_any_element(),
            );
        }
        let shown = found.len().min(MOST_SHOWN);
        while browsing.row_focus.len() < shown {
            let focus = cx.focus_handle().tab_stop(true);
            browsing.row_focus.push(focus);
        }
        let list = Self::list(browsing, &offered, &found, language, palette, window, cx);
        panel = panel.child(list);
        if found.len() > shown {
            let more = (found.len() - shown).to_string();
            panel = panel.child(line(
                fill(Key::MarketplaceMore, language, &[("count", &more)]),
                palette.text_muted,
            ));
        }
        Some(panel.into_any_element())
    }
}

/// What the panel says of the work under way, or of how the last one
/// failed.
struct Said {
    words: String,
    failed: bool,
}

impl Said {
    fn draw(self, palette: &Palette) -> Stateful<Div> {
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
        let said = line(words.clone(), color)
            .id("marketplace-status")
            .role(role)
            .aria_label(words);
        #[cfg(test)]
        let said = said.debug_selector(|| "marketplace-status".to_owned());
        said
    }
}

impl RegistryBrowser {
    /// Whether something is under way: nothing else starts.
    pub(super) const fn is_busy(&self) -> bool {
        self.task.is_some()
    }

    fn status(&self, language: Language) -> Option<Said> {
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

/// One plugin of the registry: its name and version, its publisher and
/// category, what it does and asks for, and `control` on the right.
fn listed(
    listing: &RegistryListing,
    control: AnyElement,
    language: Language,
    palette: &Palette,
) -> Stateful<Div> {
    let category = listing
        .category
        .map_or("", |category| category_name(category, language));
    row(
        format!("marketplace-row-{}", listing.id),
        format!("{} {}", listing.name, listing.version),
        [&listing.publisher, category],
        listing.summary_in(language.code()),
        &listing.asks,
        control,
        language,
        palette,
    )
}

/// One plugin of a list: its `title`, what it is `about`, its `summary`,
/// what it `asks` for, and `control` on the right.
#[allow(clippy::too_many_arguments)]
pub(super) fn row(
    id: String,
    title: String,
    about: [&str; 2],
    summary: &str,
    asks: &[AskedPermission],
    control: AnyElement,
    language: Language,
    palette: &Palette,
) -> Stateful<Div> {
    let id = SharedString::from(id);
    let about: Vec<&str> = about.into_iter().filter(|part| !part.is_empty()).collect();
    let asks: Vec<String> = asks.iter().map(|ask| asked_text(ask, language)).collect();
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(line(title.clone(), palette.text).font_weight(FontWeight::SEMIBOLD))
        .when(!about.is_empty(), |words| {
            words.child(
                line(about.join(" · "), palette.text_muted).text_size(px(font_size::CAPTION)),
            )
        })
        .when(!summary.is_empty(), |words| {
            words.child(line(summary.to_owned(), palette.text_muted))
        })
        .when(!asks.is_empty(), |words| {
            let list = asks.join(", ");
            let said = fill(Key::MarketplaceAsks, language, &[("list", &list)]);
            words.child(line(said, palette.text_muted).text_size(px(font_size::CAPTION)))
        });
    let row = div()
        .id(id.clone())
        .role(Role::ListItem)
        .aria_label(title)
        .flex()
        .items_center()
        .gap(px(spacing::M))
        .p(px(spacing::M))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(palette.border)
        .bg(palette.raised)
        .child(words)
        .child(div().flex_none().child(control));
    #[cfg(test)]
    let row = row.debug_selector(move || id.to_string());
    row
}
