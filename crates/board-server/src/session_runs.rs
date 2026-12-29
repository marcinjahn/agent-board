//! Work done in the background for one session at a time, at most one run of it per session.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio_util::task::TaskTracker;

use crate::routes::Id;

/// The sessions that have a run, and whether it is to look at the board once more before it ends.
/// The lock is never held across an await.
type Places = Mutex<HashMap<String, bool>>;

/// The runs under way of one kind of work.
#[derive(Debug, Default)]
pub(crate) struct SessionRuns {
    places: Arc<Places>,
    tracker: TaskTracker,
}

impl SessionRuns {
    /// Finishes once no run is under way. It is for a server that was asked to stop, which starts
    /// no more of them.
    pub async fn finished(&self) {
        self.tracker.close();
        self.tracker.wait().await;
    }

    /// Starts the run that `run` makes for the session. One that has a run is noted instead, so
    /// that it looks once more.
    pub fn start<R>(&self, sid: &Id, run: impl FnOnce(Place) -> R)
    where
        R: Future<Output = ()> + Send + 'static,
    {
        if let Some(place) = self.enter(sid) {
            self.tracker.spawn(run(place));
        }
    }

    fn enter(&self, sid: &Id) -> Option<Place> {
        let mut places = locked(&self.places);
        if let Some(look_again) = places.get_mut(sid.as_str()) {
            *look_again = true;
            return None;
        }
        places.insert(sid.as_str().to_owned(), false);
        Some(Place {
            places: Arc::clone(&self.places),
            sid: sid.clone(),
            left: false,
        })
    }
}

/// The place of a session's run. Dropping it gives it up.
#[derive(Debug)]
pub(crate) struct Place {
    places: Arc<Places>,
    sid: Id,
    /// Whether the run has given up its place, which another may have taken since.
    left: bool,
}

impl Place {
    /// Gives up the place, unless the run is to look once more. Tells whether it did.
    pub fn leave(&mut self) -> bool {
        let mut places = locked(&self.places);
        if let Some(look_again) = places.get_mut(self.sid.as_str())
            && std::mem::take(look_again)
        {
            return false;
        }
        places.remove(self.sid.as_str());
        self.left = true;
        true
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if !self.left {
            locked(&self.places).remove(self.sid.as_str());
        }
    }
}

fn locked(places: &Places) -> MutexGuard<'_, HashMap<String, bool>> {
    places.lock().unwrap_or_else(PoisonError::into_inner)
}
