//! What the user asked of an effect by its actions: whether each is on,
//! when it was last pressed and how often. One for each effect turned on,
//! shared by all the items that have it.

use std::sync::{Mutex, Weak};
use std::time::Instant;

use openrecord_domain::plugin::effect::{EffectAction, MAX_ACTIONS};

use super::{lock, Shared};
use crate::ports::compositor::{pressed, NOT_PRESSED};
use crate::services::plugin_actions::ActionTarget;

/// The actions of one effect.
pub(super) struct Presses {
    ids: Vec<String>,
    /// By the place of each.
    each: Mutex<Vec<Press>>,
    shared: Weak<Shared>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Press {
    on: bool,
    last: Option<Instant>,
    count: u32,
}

impl std::fmt::Debug for Presses {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Presses")
            .field("ids", &self.ids)
            .finish_non_exhaustive()
    }
}

impl Presses {
    pub(super) fn new(actions: &[EffectAction], shared: Weak<Shared>) -> Self {
        Self {
            ids: actions.iter().map(|action| action.id.clone()).collect(),
            each: Mutex::new(vec![Press::default(); actions.len()]),
            shared,
        }
    }

    /// What the shaders are given of them at `now`.
    pub(super) fn at(&self, now: Instant) -> [[f32; 4]; MAX_ACTIONS] {
        let mut given = [NOT_PRESSED; MAX_ACTIONS];
        if self.ids.is_empty() {
            return given;
        }
        for (slot, press) in given.iter_mut().zip(lock(&self.each).iter()) {
            if let Some(last) = press.last {
                *slot = pressed(press.on, now.saturating_duration_since(last), press.count);
            }
        }
        given
    }
}

impl ActionTarget for Presses {
    fn press(&self, action: &str) -> bool {
        let Some(place) = self.ids.iter().position(|id| id == action) else {
            return false;
        };
        {
            let mut presses = lock(&self.each);
            let press = &mut presses[place];
            press.on = !press.on;
            press.last = Some(Instant::now());
            press.count = press.count.saturating_add(1);
        }
        if let Some(shared) = self.shared.upgrade() {
            shared.tell();
        }
        true
    }
}
