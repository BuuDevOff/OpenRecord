//! Pictures put back in the order they are shown.
//!
//! H.264 and HEVC decoders give them in the order they are stored. One can
//! be given as soon as no later packet can be shown before it: the
//! container says from when later ones are, or the stream says how many
//! pictures it stores ahead.

use super::Picture;

/// Pictures waiting for those shown before them.
#[derive(Debug, Default)]
pub(crate) struct Order {
    waiting: Vec<Picture>,
    /// How many pictures the stream may store before one shown earlier.
    ahead: usize,
    /// Every picture up to this time was stored.
    until: Option<i64>,
    ended: bool,
}

impl Order {
    /// The stream stores up to `ahead` pictures ahead.
    pub(crate) const fn set_ahead(&mut self, ahead: usize) {
        self.ahead = ahead;
    }

    /// No picture of the packets to come is shown before `at`.
    pub(crate) fn before(&mut self, at: Option<i64>) {
        self.until = self.until.max(at);
    }

    /// Everything before a picture that nothing before it is needed for
    /// is shown before it.
    pub(crate) fn starts_again(&mut self) {
        let last = self.waiting.iter().map(|picture| picture.at).max();
        self.until = self.until.max(last);
    }

    pub(crate) fn push(&mut self, picture: Picture) {
        self.waiting.push(picture);
    }

    /// No picture comes after those waiting.
    pub(crate) const fn end(&mut self) {
        self.ended = true;
    }

    pub(crate) fn clear(&mut self) {
        self.waiting.clear();
        self.until = None;
        self.ended = false;
    }

    /// The next picture shown, once it is known to be.
    pub(crate) fn pop(&mut self) -> Option<Picture> {
        let (place, first) = self
            .waiting
            .iter()
            .enumerate()
            .min_by_key(|(_, picture)| picture.at)?;
        let ready = self.ended
            || self.waiting.len() > self.ahead
            || self.until.is_some_and(|until| first.at <= until);
        ready.then(|| self.waiting.swap_remove(place))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Planes, Surface};
    use super::*;

    struct Nothing;

    impl Surface for Nothing {
        fn planes(&self) -> Option<Planes> {
            None
        }
    }

    fn picture(at: i64) -> Picture {
        Picture {
            at,
            size: (2, 2),
            colour: super::super::Colour::default(),
            surface: Box::new(Nothing),
        }
    }

    fn all(order: &mut Order) -> Vec<i64> {
        std::iter::from_fn(|| order.pop())
            .map(|picture| picture.at)
            .collect()
    }

    #[test]
    fn the_count_of_the_stream_holds_pictures_back() {
        let mut order = Order::default();
        order.set_ahead(2);
        let mut shown = Vec::new();
        for at in [0, 4, 2, 1, 3, 8, 6, 5, 7] {
            order.push(picture(at));
            shown.extend(all(&mut order));
        }
        assert_eq!(shown, [0, 1, 2, 3, 4, 5, 6]);
        order.end();
        assert_eq!(all(&mut order), [7, 8]);
    }

    #[test]
    fn the_time_of_the_container_lets_them_go_sooner() {
        let mut order = Order::default();
        order.set_ahead(16);
        order.push(picture(0));
        order.before(Some(0));
        assert_eq!(all(&mut order), [0]);
        order.push(picture(2));
        order.before(Some(1));
        assert_eq!(all(&mut order), [0_i64; 0]);
        order.starts_again();
        assert_eq!(all(&mut order), [2]);
    }
}
