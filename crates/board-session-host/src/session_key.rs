//! Asking the session hosts for their session keys. Each answers with the digest of its key, so
//! nobody but the program it started is told the key.

use std::io;
use std::os::unix::fs::MetadataExt;

use futures_util::future::join_all;

use crate::client::{self, ClientError};
use crate::list::SESSION_TIMEOUT;
use crate::protocol::{self, Message, Role};
use crate::secret::SecretDigest;
use crate::socket_dir::{SessionName, SocketDirectory};

/// What the session hosts of a directory answered.
#[derive(Debug, Default)]
pub struct Answers {
    pub held: Vec<HeldKey>,
    /// The session hosts of an agent-board that knows no session keys.
    pub without_key: Vec<Holder>,
    /// The session hosts that are there and gave no answer in time. One that ended meanwhile is
    /// not among them.
    pub unanswered: Vec<SessionName>,
}

/// The digest of a session key, and the session host that made the key.
#[derive(Debug, Clone)]
pub struct HeldKey {
    pub digest: SecretDigest,
    pub holder: Holder,
}

/// One running session host, told from another that later has its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    name: SessionName,
    socket: SocketFile,
}

impl Holder {
    #[must_use]
    pub fn name(&self) -> &SessionName {
        &self.name
    }

    /// Whether this session host still runs, told without asking it. What cannot be told counts as
    /// gone.
    #[must_use]
    pub fn is_there(&self, dir: &SocketDirectory) -> bool {
        SocketFile::of(dir, &self.name).is_ok_and(|socket| socket == self.socket)
            && dir.is_claimed(&self.name).unwrap_or(false)
    }
}

/// What tells a control socket from a later one of the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SocketFile {
    device: u64,
    inode: u64,
    changed: (i64, i64),
}

impl SocketFile {
    fn of(dir: &SocketDirectory, name: &SessionName) -> io::Result<Self> {
        let metadata = dir.socket_path(name).symlink_metadata()?;
        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }
}

/// Asks every session host of `dir` for the digest of its session key, concurrently, with the time
/// each has in a listing. Nothing in the directory is changed.
///
/// # Errors
///
/// Returns the I/O error when the directory cannot be read.
pub async fn ask_all(dir: &SocketDirectory) -> io::Result<Answers> {
    let names = dir.sessions()?;
    let mut answers = Answers::default();
    for answer in join_all(names.into_iter().map(|name| ask(dir, name))).await {
        match answer {
            Answer::Holds(held) => answers.held.push(held),
            Answer::HasNone(host) => answers.without_key.push(host),
            Answer::Gone => {}
            Answer::Unanswered(name) => answers.unanswered.push(name),
        }
    }
    Ok(answers)
}

enum Answer {
    Holds(HeldKey),
    /// The session host knows no session keys.
    HasNone(Holder),
    Gone,
    Unanswered(SessionName),
}

async fn ask(dir: &SocketDirectory, name: SessionName) -> Answer {
    // Read before asking: a session host that takes the name meanwhile has another socket.
    let Ok(socket) = SocketFile::of(dir, &name) else {
        return Answer::Gone;
    };
    match tokio::time::timeout(SESSION_TIMEOUT, first_message(dir, &name)).await {
        Ok(Ok(Some(Message::SessionKey { digest }))) => Answer::Holds(HeldKey {
            digest,
            holder: Holder { name, socket },
        }),
        Ok(Ok(Some(Message::Refused { .. })) | Err(ClientError::Incompatible { .. })) => {
            Answer::HasNone(Holder { name, socket })
        }
        Ok(Err(ClientError::NoSuchSession(_))) => Answer::Gone,
        Ok(_) if !dir.is_claimed(&name).unwrap_or(true) => Answer::Gone,
        Ok(_) | Err(_) => Answer::Unanswered(name),
    }
}

async fn first_message(
    dir: &SocketDirectory,
    name: &SessionName,
) -> Result<Option<Message>, ClientError> {
    let mut connection = client::connect(dir, name, Role::SessionKey).await?;
    Ok(protocol::read_message(&mut connection.stream).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::SessionKey;
    use crate::test_support::{Fixture, name, send_key_digest, session_host_hello};

    fn digest() -> SecretDigest {
        SessionKey::random().unwrap().digest()
    }

    #[tokio::test]
    async fn every_session_host_answers_for_its_own_session_key() {
        let fixture = Fixture::new();
        let keys = [(name("api"), digest()), (name("web"), digest())];
        let hosts = keys.clone().map(|(name, digest)| {
            Fixture::serve(fixture.bind(&name), session_host_hello(), move |stream| {
                send_key_digest(stream, digest)
            })
        });

        let answers = ask_all(&fixture.dir).await.unwrap();

        let held: Vec<_> = answers
            .held
            .iter()
            .map(|held| (held.holder.name().clone(), held.digest))
            .collect();
        assert_eq!(held, keys);
        assert_eq!(answers.unanswered, Vec::<SessionName>::new());
        for host in hosts {
            host.join().unwrap();
        }
    }

    #[tokio::test]
    async fn a_session_host_that_refuses_the_role_has_no_session_key() {
        let fixture = Fixture::new();
        let older = name("older");
        let _claim = fixture.dir.claim(&older).unwrap();
        let host = Fixture::serve(
            fixture.bind(&older),
            session_host_hello(),
            |mut stream| async move {
                let refused = Message::Refused {
                    reason: "unknown role".to_owned(),
                };
                protocol::write_message(&mut stream, &refused)
                    .await
                    .unwrap();
            },
        );

        let answers = ask_all(&fixture.dir).await.unwrap();

        assert!(answers.held.is_empty());
        assert_eq!(answers.unanswered, Vec::<SessionName>::new());
        let without_key: Vec<_> = answers.without_key.iter().map(Holder::name).collect();
        assert_eq!(without_key, [&older]);
        host.join().unwrap();
    }

    #[tokio::test]
    async fn a_socket_nobody_listens_on_counts_only_while_its_name_is_claimed() {
        let fixture = Fixture::new();
        let (left, starting) = (name("left"), name("starting"));
        fixture.leave_socket(&left);
        fixture.leave_socket(&starting);
        let _claim = fixture.dir.claim(&starting).unwrap();

        let answers = ask_all(&fixture.dir).await.unwrap();

        assert!(answers.held.is_empty());
        assert!(answers.without_key.is_empty());
        assert_eq!(answers.unanswered, [starting]);
        assert!(fixture.dir.socket_path(&left).exists());
    }

    #[tokio::test]
    async fn a_session_host_that_says_nothing_is_unanswered() {
        let fixture = Fixture::new();
        let silent = name("silent");
        let _claim = fixture.dir.claim(&silent).unwrap();
        // The kernel takes the connection, and nobody answers on it.
        let _listener = fixture.bind(&silent);

        let answers = ask_all(&fixture.dir).await.unwrap();

        assert_eq!(answers.unanswered, [silent]);
    }

    #[tokio::test]
    async fn the_holder_of_a_session_key_is_gone_with_its_claim_or_its_socket() {
        let fixture = Fixture::new();
        let api = name("api");
        let claim = fixture.dir.claim(&api).unwrap();
        let host = Fixture::serve(fixture.bind(&api), session_host_hello(), |stream| {
            send_key_digest(stream, digest())
        });
        let answers = ask_all(&fixture.dir).await.unwrap();
        host.join().unwrap();
        let holder = &answers.held[0].holder;
        assert!(holder.is_there(&fixture.dir));

        claim.release().unwrap();
        assert!(!holder.is_there(&fixture.dir));

        // Another session host takes the name.
        let _claim = fixture.dir.claim(&api).unwrap();
        let first = fixture.dir.socket_path(&api);
        std::fs::rename(&first, first.with_extension("old")).unwrap();
        fixture.leave_socket(&api);
        assert!(!holder.is_there(&fixture.dir));

        std::fs::remove_file(&first).unwrap();
        assert!(!holder.is_there(&fixture.dir));
    }
}
