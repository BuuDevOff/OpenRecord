//! The graphics cards of the computer, for the choice of the one that
//! composes and encodes the outputs (`TASK.md` 11.7, ADR-0345).
//!
//! A card is kept by what it is, its maker and model numbers, never by its
//! name or by the identifier the system gives it, which changes at each
//! start of the computer. A card chosen and no longer there is
//! [`CardChoice::Missing`]: the outputs then use the automatic choice and
//! say so, and the choice stays for when the card is back.

use crate::ApplicationError;

/// The most cards of one model told apart.
pub const MAX_SAME_CARDS: u8 = 16;

/// Which graphics card, as the preferences keep it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GraphicsCardId {
    /// The PCI vendor number.
    pub vendor_id: u32,
    /// The PCI device number of that vendor.
    pub device_id: u32,
    /// Its place among the cards of the same model, from 0, in the order
    /// the system lists them.
    pub copy: u8,
}

impl GraphicsCardId {
    /// Whether a list of at most [`MAX_SAME_CARDS`] cards of a model can
    /// hold it.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.copy < MAX_SAME_CARDS
    }
}

/// A graphics card of the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicsCard {
    /// Which one.
    pub id: GraphicsCardId,
    /// What the system calls it. For the page only, never logged.
    pub name: String,
    /// Its own memory in bytes; 0 when it only has the computer's.
    pub dedicated_memory: u64,
}

/// Lists the graphics cards of the computer.
pub trait GraphicsCards: Send + Sync {
    /// The hardware graphics cards, the one the system uses first at the
    /// front. No device is made on any.
    ///
    /// # Errors
    ///
    /// When the system does not list them.
    fn cards(&self) -> Result<Vec<GraphicsCard>, ApplicationError>;

    /// The user chose another card and the preferences keep it: get ready
    /// for the next output, which may make a device on it. Blocks: call it
    /// off the UI thread.
    fn choice_saved(&self) {}
}

/// The identities of cards listed as `(vendor, device)`, in the same
/// order: cards of one model are numbered as they come.
#[must_use]
pub fn identities(listed: &[(u32, u32)]) -> Vec<GraphicsCardId> {
    listed
        .iter()
        .enumerate()
        .map(|(place, &(vendor_id, device_id))| {
            let before = &listed[..place];
            let same = before.iter().filter(|other| **other == listed[place]);
            GraphicsCardId {
                vendor_id,
                device_id,
                copy: u8::try_from(same.count()).unwrap_or(u8::MAX),
            }
        })
        .collect()
}

/// What a saved choice means among the cards there are now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardChoice<T> {
    /// None was chosen: the first card whose encoder is used.
    Automatic,
    /// The card chosen, there.
    Card(T),
    /// The card chosen is not there: as [`Self::Automatic`], and said.
    Missing,
}

/// What `chosen` means among `cards`, each found by its identity.
pub fn resolve<T>(
    chosen: Option<GraphicsCardId>,
    cards: impl IntoIterator<Item = (GraphicsCardId, T)>,
) -> CardChoice<T> {
    let Some(chosen) = chosen else {
        return CardChoice::Automatic;
    };
    cards
        .into_iter()
        .find(|(id, _)| *id == chosen)
        .map_or(CardChoice::Missing, |(_, card)| CardChoice::Card(card))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NVIDIA: (u32, u32) = (0x10DE, 0x2684);
    const INTEL: (u32, u32) = (0x8086, 0xA780);

    #[test]
    fn cards_of_one_model_are_numbered_in_their_order() {
        let ids = identities(&[INTEL, NVIDIA, NVIDIA]);
        assert_eq!(ids.iter().map(|id| id.copy).collect::<Vec<_>>(), [0, 0, 1]);
        assert_eq!((ids[2].vendor_id, ids[2].device_id), NVIDIA);
        assert!(ids.iter().all(|id| id.is_valid()));
    }

    #[test]
    fn a_choice_is_the_card_it_names_or_said_to_be_missing() {
        let both = identities(&[INTEL, NVIDIA]);
        let listed = || both.iter().copied().zip(["first", "second"]);
        assert_eq!(resolve(None, listed()), CardChoice::Automatic);
        assert_eq!(resolve(Some(both[1]), listed()), CardChoice::Card("second"));
        // The card was taken out, or it is the second of a pair that is
        // one card now.
        assert_eq!(
            resolve(Some(both[1]), listed().take(1)),
            CardChoice::Missing
        );
        let second = GraphicsCardId { copy: 1, ..both[1] };
        assert_eq!(resolve(Some(second), listed()), CardChoice::Missing);
    }
}
