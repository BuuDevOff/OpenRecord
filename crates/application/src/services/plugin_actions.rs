//! What the user can ask of the plugins, by a shortcut of their choice or a
//! button (ADR-0462): the actions a program offers while it runs, and those
//! of an effect of the graphics card.
//!
//! One [`PluginActions`] is shared by those who offer and by the interface.
//! An offer lasts as long as its [`Offering`] is kept, so an action never
//! outlives what does it. [`PluginActions::press`] hands a press to the
//! [`ActionTarget`] of the offer. Every action listed here can be given a
//! global shortcut in Settings, whoever offers it.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use futures::channel::mpsc;
use futures::StreamExt;
use openrecord_domain::plugin::settings::{is_setting_key, LocalText};
use openrecord_domain::plugin::PluginId;

/// Most actions one plugin offers.
pub const MAX_ACTIONS: usize = 16;

/// One action, by its plugin and its own name there.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionId {
    /// The plugin that offers it.
    pub plugin: PluginId,
    /// Its name in the plugin: the rule of a setting's key.
    pub action: String,
}

impl ActionId {
    /// The action `action` of `plugin`; `None` when it is no name of one.
    #[must_use]
    pub fn new(plugin: PluginId, action: &str) -> Option<Self> {
        is_setting_key(action).then(|| Self {
            plugin,
            action: action.to_owned(),
        })
    }

    /// What [`fmt::Display`] wrote: `org.example.timer:start`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (plugin, action) = text.split_once(':')?;
        Self::new(PluginId::parse(plugin).ok()?, action)
    }
}

impl fmt::Display for ActionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.plugin, self.action)
    }
}

/// An action as it is offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAction {
    /// Its name in the plugin.
    pub action: String,
    /// What the user reads.
    pub label: LocalText,
}

/// An action the user can ask for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginAction {
    /// Which it is.
    pub id: ActionId,
    /// The name of its plugin.
    pub plugin_name: String,
    /// What the user reads.
    pub label: LocalText,
}

/// Does what is asked. Called on the thread of the interface: returns at
/// once.
pub trait ActionTarget: Send + Sync + fmt::Debug {
    /// The user asked for `action`, one of those offered. `false` when it
    /// could not be handed on.
    fn press(&self, action: &str) -> bool;
}

#[derive(Debug)]
struct Offer {
    /// Which [`Offering`] it is of.
    number: u64,
    name: String,
    actions: Vec<NewAction>,
    target: Arc<dyn ActionTarget>,
}

#[derive(Debug, Default)]
struct Table {
    offers: BTreeMap<PluginId, Offer>,
    /// Grows with each offer.
    last: u64,
    /// Who is told of a change; one wake for several close together.
    watchers: Vec<mpsc::Sender<()>>,
}

impl Table {
    fn changed(&mut self) {
        self.watchers
            .retain_mut(|watcher| match watcher.try_send(()) {
                Ok(()) => true,
                Err(error) => !error.is_disconnected(),
            });
    }
}

/// The actions the user can ask for now.
#[derive(Debug, Default)]
pub struct PluginActions {
    table: Mutex<Table>,
}

/// Keeps the actions of one plugin offered until it is dropped.
#[derive(Debug)]
#[must_use = "the actions are withdrawn when it is dropped"]
pub struct Offering {
    actions: Weak<PluginActions>,
    plugin: PluginId,
    number: u64,
}

impl Drop for Offering {
    fn drop(&mut self) {
        let Some(actions) = self.actions.upgrade() else {
            return;
        };
        let mut table = actions.table();
        let ours = |offer: &Offer| offer.number == self.number;
        if table.offers.get(&self.plugin).is_some_and(ours) {
            let gone = table.offers.remove(&self.plugin);
            table.changed();
            drop(table);
            // Its target may do more than free memory: not under the lock.
            drop(gone);
        }
    }
}

/// Tells of changes, from [`PluginActions::watch`].
#[derive(Debug)]
pub struct ActionsWatch {
    receiver: mpsc::Receiver<()>,
}

impl ActionsWatch {
    /// Wait until the actions changed since the last call. `false` once
    /// they are gone.
    pub async fn changed(&mut self) -> bool {
        self.receiver.next().await.is_some()
    }
}

impl PluginActions {
    /// Let the user ask for `actions` of `plugin`, called `name`, in place
    /// of those it offered before; `target` does them. `None` when there are
    /// more than [`MAX_ACTIONS`], a name twice, or one that is no name.
    #[must_use]
    pub fn offer(
        self: &Arc<Self>,
        plugin: &PluginId,
        name: &str,
        actions: Vec<NewAction>,
        target: Arc<dyn ActionTarget>,
    ) -> Option<Offering> {
        let twice = |(at, one): (usize, &NewAction)| {
            actions[..at].iter().any(|other| other.action == one.action)
        };
        if actions.len() > MAX_ACTIONS
            || !actions.iter().all(|one| is_setting_key(&one.action))
            || actions.iter().enumerate().any(twice)
        {
            return None;
        }
        let mut table = self.table();
        table.last += 1;
        let number = table.last;
        let offer = Offer {
            number,
            name: name.to_owned(),
            actions,
            target,
        };
        let before = table.offers.insert(plugin.clone(), offer);
        table.changed();
        drop(table);
        drop(before);
        Some(Offering {
            actions: Arc::downgrade(self),
            plugin: plugin.clone(),
            number,
        })
    }

    /// Every action, by plugin, each plugin's in its own order.
    #[must_use]
    pub fn all(&self) -> Vec<PluginAction> {
        let table = self.table();
        table
            .offers
            .iter()
            .flat_map(|(plugin, offer)| of(plugin, offer))
            .collect()
    }

    /// Those of `plugin`.
    #[must_use]
    pub fn of(&self, plugin: &PluginId) -> Vec<PluginAction> {
        let table = self.table();
        table
            .offers
            .get(plugin)
            .map_or_else(Vec::new, |offer| of(plugin, offer).collect())
    }

    /// Ask for `id`. `false` when it is not offered any more or could not be
    /// handed on.
    pub fn press(&self, id: &ActionId) -> bool {
        let target = {
            let table = self.table();
            table
                .offers
                .get(&id.plugin)
                .filter(|offer| offer.actions.iter().any(|one| one.action == id.action))
                .map(|offer| Arc::clone(&offer.target))
        };
        // Not under the lock: the target may offer or withdraw.
        target.is_some_and(|target| target.press(&id.action))
    }

    /// Be told when the actions change.
    #[must_use]
    pub fn watch(&self) -> ActionsWatch {
        // No buffer: the one sender has one slot, where wakes merge.
        let (sender, receiver) = mpsc::channel(0);
        self.table().watchers.push(sender);
        ActionsWatch { receiver }
    }

    fn table(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn of<'a>(plugin: &'a PluginId, offer: &'a Offer) -> impl Iterator<Item = PluginAction> + 'a {
    offer.actions.iter().map(|one| PluginAction {
        id: ActionId {
            plugin: plugin.clone(),
            action: one.action.clone(),
        },
        plugin_name: offer.name.clone(),
        label: one.label.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default)]
    struct Pressed(Mutex<Vec<String>>);

    impl ActionTarget for Pressed {
        fn press(&self, action: &str) -> bool {
            self.0.lock().unwrap().push(action.to_owned());
            true
        }
    }

    fn plugin(text: &str) -> PluginId {
        PluginId::parse(text).unwrap()
    }

    fn action(name: &str) -> NewAction {
        let label = [("en", name), ("fr", "Partir")].map(|(l, t)| (l.to_owned(), t.to_owned()));
        NewAction {
            action: name.to_owned(),
            label: LocalText::new(label.into()).unwrap(),
        }
    }

    fn names(actions: &PluginActions) -> Vec<String> {
        actions.all().iter().map(|one| one.id.to_string()).collect()
    }

    #[test]
    fn an_action_is_pressed_while_it_is_offered() {
        let actions = Arc::new(PluginActions::default());
        let target = Arc::new(Pressed::default());
        let timer = plugin("org.example.timer");
        let offer = |list| actions.offer(&timer, "Timer", list, target.clone());
        let offering = offer(vec![action("start"), action("reset")]).unwrap();
        assert_eq!(
            names(&actions),
            ["org.example.timer:start", "org.example.timer:reset"]
        );
        assert_eq!(actions.of(&timer)[0].label.in_language("fr"), "Partir");
        assert_eq!(actions.of(&plugin("org.example.other")), []);
        let id = |name| ActionId::new(timer.clone(), name).unwrap();
        assert!(actions.press(&id("reset")));
        assert!(!actions.press(&id("stop")), "never offered");
        assert_eq!(*target.0.lock().unwrap(), ["reset"]);

        // A new offer takes the place of the one before, which then
        // withdraws nothing.
        let second = offer(vec![action("stop")]).unwrap();
        drop(offering);
        assert_eq!(names(&actions), ["org.example.timer:stop"]);
        drop(second);
        assert_eq!(names(&actions), Vec::<String>::new());
        assert!(!actions.press(&id("stop")));
    }

    #[test]
    fn an_offer_that_breaks_a_rule_changes_nothing() {
        let actions = Arc::new(PluginActions::default());
        let target = Arc::new(Pressed::default());
        let timer = plugin("org.example.timer");
        let offer = |list| actions.offer(&timer, "Timer", list, target.clone());
        let _kept = offer(vec![action("start")]).unwrap();
        assert!(offer(vec![action("a"), action("a")]).is_none());
        let many = (0..=MAX_ACTIONS).map(|n| action(&format!("a{n}")));
        assert!(offer(many.collect()).is_none());
        let mut bad = action("a");
        bad.action = "a:b".into();
        assert!(offer(vec![bad]).is_none());
        assert_eq!(names(&actions), ["org.example.timer:start"]);
    }

    #[test]
    fn who_watches_is_woken_once_for_changes_close_together() {
        use futures::FutureExt;

        let actions = Arc::new(PluginActions::default());
        let mut watch = actions.watch();
        assert_eq!(watch.changed().now_or_never(), None);
        let target = Arc::new(Pressed::default());
        let offering = actions.offer(&plugin("a.b"), "A", vec![action("go")], target);
        drop(offering);
        assert_eq!(watch.changed().now_or_never(), Some(true));
        assert_eq!(watch.changed().now_or_never(), None);
        drop(actions);
        assert_eq!(watch.changed().now_or_never(), Some(false));
    }

    #[test]
    fn an_identifier_reads_as_it_is_written() {
        let id = ActionId::parse("org.my-example.timer:start_1").unwrap();
        assert_eq!(id.plugin.as_str(), "org.my-example.timer");
        assert_eq!(id.action, "start_1");
        assert_eq!(ActionId::parse(&id.to_string()), Some(id));
        for bad in [
            "",
            "start",
            "timer:start",
            "org.example:",
            "org.example:A",
            "a.b:c:d",
        ] {
            assert_eq!(ActionId::parse(bad), None, "{bad}");
        }
    }
}
