//! The display languages the user asked the operating system for
//! (ADR-0118).
//!
//! The interface follows the first of them it has a translation for,
//! unless the user picked a language in Settings > General. The port only
//! reports what the system says: which languages the interface offers,
//! and how a tag maps to one, is decided by the UI.

/// The user's preferred display languages, as the operating system has
/// them.
pub trait SystemLanguages: Send + Sync {
    /// The preferred display languages, most preferred first, as the
    /// system writes them: BCP 47 tags (`fr-FR`, `en-US`) on Windows and
    /// macOS, POSIX locale names (`fr_FR.UTF-8`) on Linux. Empty when the
    /// system names none or cannot be asked. Reading it is quick and
    /// never waits on a device or the network.
    fn preferred(&self) -> Vec<String>;
}

/// A fixed list of languages: none for a build that cannot ask the
/// system, or a chosen list in tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FixedLanguages {
    tags: Vec<String>,
}

impl FixedLanguages {
    /// No language: the interface falls back to English.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// The languages `tags`, most preferred first.
    #[must_use]
    pub fn new<I, S>(tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            tags: tags.into_iter().map(Into::into).collect(),
        }
    }
}

impl SystemLanguages for FixedLanguages {
    fn preferred(&self) -> Vec<String> {
        self.tags.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixed_list_answers_in_its_order() {
        assert_eq!(FixedLanguages::none().preferred(), Vec::<String>::new());
        let fixed = FixedLanguages::new(["fr-CA", "en-US"]);
        assert_eq!(fixed.preferred(), vec!["fr-CA", "en-US"]);
        let port: &dyn SystemLanguages = &fixed;
        assert_eq!(port.preferred().len(), 2);
    }
}
