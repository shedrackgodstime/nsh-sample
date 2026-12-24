//! When the app may require network.
//!
//! Offline-first default: almost never. Only explicit rare actions.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkNeed {
    None,
    Preferred, // better if online, but local/degraded is fine
    Required,  // cannot complete without network now
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    SaveLocalProgress,
    SaveBookmark,
    ReadCachedContent,
    SyncInBackground,
    MakePayment,
    FetchMissingRequiredContent,
    SignIn,
}

pub fn network_need(action: ActionKind, has_local_required_data: bool) -> NetworkNeed {
    match action {
        ActionKind::SaveLocalProgress | ActionKind::SaveBookmark | ActionKind::ReadCachedContent => {
            NetworkNeed::None
        }
        ActionKind::SyncInBackground | ActionKind::SignIn => NetworkNeed::Preferred,
        ActionKind::MakePayment => NetworkNeed::Required,
        ActionKind::FetchMissingRequiredContent => {
            if has_local_required_data {
                NetworkNeed::None
            } else {
                NetworkNeed::Required
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_is_offline() {
        assert_eq!(network_need(ActionKind::SaveBookmark, false), NetworkNeed::None);
    }

    #[test]
    fn sync_is_background_preferred() {
        assert_eq!(network_need(ActionKind::SyncInBackground, false), NetworkNeed::Preferred);
    }

    #[test]
    fn payment_requires_network() {
        assert_eq!(network_need(ActionKind::MakePayment, false), NetworkNeed::Required);
    }

    #[test]
    fn missing_content_requires_network_only_when_not_local() {
        assert_eq!(network_need(ActionKind::FetchMissingRequiredContent, true), NetworkNeed::None);
        assert_eq!(
            network_need(ActionKind::FetchMissingRequiredContent, false),
            NetworkNeed::Required
        );
    }
}
