//! The subscriptions that stay stored while push notifications are off, so that they can still be
//! seen, checked and ended.

use std::sync::{Arc, Mutex, PoisonError};

use board_core::config::{PushNotifications, PushOff, PushSettings};
use board_core::private_directory::PrivateDirectory;

use super::subscriptions::{SubscriptionStore, SubscriptionStoreError};

pub(crate) struct KeptSubscriptions {
    directory: Option<PrivateDirectory>,
    /// One store for every request, as the directory takes one writer at a time.
    opened: Mutex<Option<Arc<SubscriptionStore>>>,
}

impl KeptSubscriptions {
    /// Touches nothing on disk.
    pub fn new(settings: &PushSettings) -> Self {
        let directory = match settings.notifications {
            PushNotifications::Off(PushOff::NotOn) => settings
                .private_directory
                .clone()
                .map(PrivateDirectory::new),
            // A board with its own state reads no directory that was not named for it, whatever
            // the settings hold. With push on, the engine has the store.
            PushNotifications::Off(PushOff::OwnStateWithoutPrivateDirectory)
            | PushNotifications::On { .. } => None,
        };
        Self {
            directory,
            opened: Mutex::default(),
        }
    }

    /// The store, or `None` when this board may read none. Opening it makes no directory and no
    /// file. Blocks on the disk.
    pub fn open(&self) -> Result<Option<Arc<SubscriptionStore>>, SubscriptionStoreError> {
        let Some(directory) = &self.directory else {
            return Ok(None);
        };
        // A store is only ever put in whole, so a panic cannot leave it half done.
        let mut opened = self.opened.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(store) = &*opened {
            return Ok(Some(Arc::clone(store)));
        }
        let store = Arc::new(SubscriptionStore::open(directory.clone())?);
        Ok(Some(Arc::clone(opened.insert(store))))
    }
}
