//! Freshness/authority for read models.
//!
//! Prevents "not fetched yet" from being rendered as "empty".
//! Pairs naturally with query/DataSlot state.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// Never loaded for this account/scope.
    Unknown,
    /// Loaded and confirmed to be empty.
    KnownEmpty,
    /// Loaded and has data.
    KnownPresent,
    /// Had data before; may be out of date but still usable.
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    LocalDurable,
    ServerAuthoritative,
    LocalPendingWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataState {
    pub freshness: Freshness,
    pub source: Source,
    pub reconciling: bool,
}

impl DataState {
    pub fn unknown() -> Self {
        Self { freshness: Freshness::Unknown, source: Source::LocalDurable, reconciling: false }
    }

    pub fn from_local_presence(has_items: bool) -> Self {
        Self {
            freshness: if has_items { Freshness::KnownPresent } else { Freshness::KnownEmpty },
            source: Source::LocalDurable,
            reconciling: false,
        }
    }

    pub fn server(has_items: bool) -> Self {
        Self {
            freshness: if has_items { Freshness::KnownPresent } else { Freshness::KnownEmpty },
            source: Source::ServerAuthoritative,
            reconciling: false,
        }
    }

    pub fn stale_local(has_items: bool) -> Self {
        Self {
            freshness: if has_items { Freshness::Stale } else { Freshness::Unknown },
            source: Source::LocalDurable,
            reconciling: true,
        }
    }

    pub fn has_usable_data(self) -> bool {
        matches!(self.freshness, Freshness::KnownPresent | Freshness::Stale)
    }

    pub fn is_authoritatively_empty(self) -> bool {
        self.freshness == Freshness::KnownEmpty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_is_not_empty() {
        let s = DataState::unknown();
        assert!(!s.is_authoritatively_empty());
        assert!(!s.has_usable_data());
    }

    #[test]
    fn known_empty_is_explicit() {
        let s = DataState::server(false);
        assert!(s.is_authoritatively_empty());
    }

    #[test]
    fn stale_data_is_still_usable() {
        let s = DataState::stale_local(true);
        assert!(s.has_usable_data());
        assert!(s.reconciling);
    }
}
