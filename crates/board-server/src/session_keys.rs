//! Whose session key a request shows: the session host that made it. The server knows a key only by
//! its digest, which it asks the session hosts for and keeps in memory.

use std::collections::HashMap;
use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use board_session_host::secret::SecretDigest;
use board_session_host::session_key::{self, Answers, Holder};
use board_session_host::socket_dir::{SessionName, SocketDirectory};

/// How long a key that no session host has is taken for dead without asking again.
const DEAD_FOR: Duration = Duration::from_secs(30);

/// What asking for the session host of a key came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Resolution {
    Host(SessionName),
    /// Every session host answered, and none has the key.
    Dead,
    /// None of those that answered has the key, and these did not answer.
    Unanswered(Vec<SessionName>),
}

/// The digests the session hosts gave, and those that none of them has.
#[derive(Debug, Default)]
pub(crate) struct SessionKeys {
    known: Mutex<Known>,
}

#[derive(Debug, Default)]
struct Known {
    holders: HashMap<SecretDigest, Holder>,
    dead_since: HashMap<SecretDigest, Instant>,
}

impl SessionKeys {
    /// The session host of the key with `digest`, asked for only when it is not known already.
    ///
    /// # Errors
    ///
    /// Fails when the control socket directory cannot be read.
    pub async fn resolve(
        &self,
        directory: &SocketDirectory,
        digest: SecretDigest,
    ) -> io::Result<Resolution> {
        let recalled = self.known().recall(digest, directory, Instant::now());
        match recalled {
            Some(resolution) => Ok(resolution),
            None => self.resolve_afresh(directory, digest).await,
        }
    }

    /// The session host of the key with `digest`, as the session hosts say now.
    ///
    /// # Errors
    ///
    /// Fails when the control socket directory cannot be read.
    pub async fn resolve_afresh(
        &self,
        directory: &SocketDirectory,
        digest: SecretDigest,
    ) -> io::Result<Resolution> {
        let answers = session_key::ask_all(directory).await?;
        Ok(self.known().learn(answers, digest, Instant::now()))
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Known {
    /// What is known of `digest` without asking, if that is still so.
    fn recall(
        &self,
        digest: SecretDigest,
        directory: &SocketDirectory,
        now: Instant,
    ) -> Option<Resolution> {
        if let Some(holder) = self.holders.get(&digest) {
            return holder
                .is_there(directory)
                .then(|| Resolution::Host(holder.name().clone()));
        }
        self.dead_since
            .get(&digest)
            .is_some_and(|&since| is_recent(since, now))
            .then_some(Resolution::Dead)
    }

    /// Takes in what the session hosts answered, and tells what that makes of `digest`.
    fn learn(&mut self, answers: Answers, digest: SecretDigest, now: Instant) -> Resolution {
        let Answers { held, unanswered } = answers;
        self.holders
            .retain(|_, holder| unanswered.contains(holder.name()));
        self.holders
            .extend(held.iter().map(|key| (key.digest, key.holder.clone())));
        self.dead_since.retain(|_, since| is_recent(*since, now));

        // A holder that gave no answer now is not enough: whoever asks afresh wants its answer.
        if let Some(key) = held.iter().find(|key| key.digest == digest) {
            self.dead_since.remove(&digest);
            Resolution::Host(key.holder.name().clone())
        } else if unanswered.is_empty() {
            self.dead_since.insert(digest, now);
            Resolution::Dead
        } else {
            Resolution::Unanswered(unanswered)
        }
    }
}

fn is_recent(since: Instant, now: Instant) -> bool {
    now.saturating_duration_since(since) < DEAD_FOR
}

#[cfg(test)]
pub(crate) mod tests {
    use std::os::unix::net::UnixListener as StdUnixListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use board_session_host::protocol::{self, Hello, Message, Role};
    use board_session_host::secret::SessionKey;
    use board_session_host::socket_dir::NameClaim;
    use tokio::net::UnixListener;
    use tokio::task::JoinHandle;

    use super::*;

    fn directory() -> (tempfile::TempDir, SocketDirectory) {
        let sockets = tempfile::tempdir().unwrap();
        let directory = SocketDirectory::new(sockets.path().to_owned());
        (sockets, directory)
    }

    fn digest() -> SecretDigest {
        SessionKey::random().unwrap().digest()
    }

    /// A stand-in session host that holds a session key, and counts how often it is asked.
    pub(crate) struct Host {
        name: SessionName,
        digest: SecretDigest,
        asked: Arc<AtomicUsize>,
        serving: JoinHandle<()>,
        claim: NameClaim,
    }

    impl Host {
        fn start(directory: &SocketDirectory, name: &str) -> Self {
            Self::holding(directory, name, digest())
        }

        pub(crate) fn holding(
            directory: &SocketDirectory,
            name: &str,
            digest: SecretDigest,
        ) -> Self {
            let name: SessionName = name.parse().unwrap();
            let claim = directory.claim(&name).unwrap();
            let listener = StdUnixListener::bind(directory.socket_path(&name)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let listener = UnixListener::from_std(listener).unwrap();
            let asked = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&asked);
            let serving = tokio::spawn(async move {
                loop {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    counted.fetch_add(1, Ordering::Relaxed);
                    let hello = Hello::new(Role::SessionHost);
                    protocol::accept(&mut stream, &hello).await.unwrap();
                    protocol::write_message(&mut stream, &Message::SessionKey { digest })
                        .await
                        .unwrap();
                }
            });
            Self {
                name,
                digest,
                asked,
                serving,
                claim,
            }
        }

        fn asked(&self) -> usize {
            self.asked.load(Ordering::Relaxed)
        }

        /// Goes as a session host does.
        async fn end(self, directory: &SocketDirectory) {
            self.serving.abort();
            let _ = self.serving.await;
            std::fs::remove_file(directory.socket_path(&self.name)).unwrap();
            self.claim.release().unwrap();
        }
    }

    #[tokio::test]
    async fn a_known_session_key_resolves_without_asking_again() {
        let (_sockets, directory) = directory();
        let api = Host::start(&directory, "api");
        let keys = SessionKeys::default();

        for _ in 0..3 {
            let resolution = keys.resolve(&directory, api.digest).await.unwrap();
            assert_eq!(resolution, Resolution::Host(api.name.clone()));
        }

        assert_eq!(api.asked(), 1);
    }

    #[tokio::test]
    async fn a_fresh_answer_is_always_asked_for() {
        let (_sockets, directory) = directory();
        let api = Host::start(&directory, "api");
        let keys = SessionKeys::default();

        for _ in 0..2 {
            keys.resolve_afresh(&directory, api.digest).await.unwrap();
        }

        assert_eq!(api.asked(), 2);
    }

    #[tokio::test]
    async fn a_dead_session_key_does_not_ask_every_session_host_each_time() {
        let (_sockets, directory) = directory();
        let api = Host::start(&directory, "api");
        let keys = SessionKeys::default();
        let dead = digest();

        for _ in 0..3 {
            let resolution = keys.resolve(&directory, dead).await.unwrap();
            assert_eq!(resolution, Resolution::Dead);
        }

        assert_eq!(api.asked(), 1);
    }

    #[test]
    fn a_dead_session_key_is_forgotten_after_a_while() {
        let (_sockets, directory) = directory();
        let (dead, now) = (digest(), Instant::now());
        let mut known = Known::default();
        assert_eq!(known.learn(Answers::default(), dead, now), Resolution::Dead);

        let shortly = now + DEAD_FOR / 2;
        assert_eq!(
            known.recall(dead, &directory, shortly),
            Some(Resolution::Dead)
        );
        assert_eq!(known.recall(dead, &directory, now + DEAD_FOR), None);
        known.learn(Answers::default(), digest(), now + DEAD_FOR);
        assert_eq!(known.dead_since.len(), 1);
    }

    #[tokio::test]
    async fn the_session_key_of_a_session_host_that_is_gone_does_not_resolve() {
        let (_sockets, directory) = directory();
        let first = Host::start(&directory, "api");
        let key = first.digest;
        let keys = SessionKeys::default();
        keys.resolve(&directory, key).await.unwrap();

        first.end(&directory).await;
        let second = Host::start(&directory, "api");

        assert_eq!(
            keys.resolve(&directory, key).await.unwrap(),
            Resolution::Dead
        );
        assert_eq!(
            keys.resolve(&directory, second.digest).await.unwrap(),
            Resolution::Host(second.name.clone())
        );
    }

    #[tokio::test]
    async fn a_session_key_is_not_dead_while_a_session_host_gives_no_answer() {
        let (_sockets, directory) = directory();
        let silent: SessionName = "silent".parse().unwrap();
        let _claim = directory.claim(&silent).unwrap();
        // The kernel takes the connections, and nobody answers on them.
        let _listener = StdUnixListener::bind(directory.socket_path(&silent)).unwrap();
        let keys = SessionKeys::default();
        let key = digest();

        assert_eq!(
            keys.resolve(&directory, key).await.unwrap(),
            Resolution::Unanswered(vec![silent])
        );
        assert!(keys.known().dead_since.is_empty());
    }
}
