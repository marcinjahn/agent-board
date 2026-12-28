//! The git directory that a read uses in place of the repository's own.
//!
//! It has a fixed configuration and no hooks, and is gone when the read ends. What it takes from
//! the repository is data: the attributes, where a shallow history ends, and the names and ids of
//! an index. A session can put any file in the place of one of these, a link to a working file
//! included, so their content is handed over from memory and never written here.

use std::fmt::Write as _;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, symlink};
use std::path::{Path, PathBuf};

use board_core::private_directory::PrivateDirectory;

use super::commits::ObjectId;
use super::files::Tree;
use super::memory::MemoryFile;
use super::refused;

/// How large a list of rules can be.
pub(super) const MAX_RULES_BYTES: u64 = 1 << 20;

const PACKS: &str = "objects/pack";

/// How a repository names its objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ObjectFormat {
    Sha1,
    Sha256,
}

impl ObjectFormat {
    pub fn from_name(name: &[u8]) -> Option<Self> {
        match name {
            b"sha1" => Some(Self::Sha1),
            b"sha256" => Some(Self::Sha256),
            _ => None,
        }
    }

    const fn configuration(self) -> &'static str {
        match self {
            Self::Sha1 => "[core]\n\trepositoryformatversion = 0\n\tbare = true\n",
            Self::Sha256 => {
                "[core]\n\trepositoryformatversion = 1\n\tbare = true\n\
                 [extensions]\n\tobjectformat = sha256\n"
            }
        }
    }
}

/// Removed with all it holds when dropped, which blocks for a moment.
#[derive(Debug)]
pub(super) struct NeutralDirectory {
    path: PathBuf,
    /// What its links lead to.
    held: Vec<MemoryFile>,
}

impl Drop for NeutralDirectory {
    fn drop(&mut self) {
        remove(&self.path);
    }
}

impl NeutralDirectory {
    pub fn in_private(
        private: &PrivateDirectory,
        format: ObjectFormat,
        common: &Path,
    ) -> io::Result<Self> {
        private.ensure().map_err(io::Error::other)?;
        Self::in_directory(private.path(), format, common)
    }

    /// For the repository whose canonical common directory is `common`.
    pub fn in_directory(directory: &Path, format: ObjectFormat, common: &Path) -> io::Result<Self> {
        let path = directory.canonicalize()?.join(unique_name()?);
        create_directory(&path)?;
        let mut neutral = Self {
            path,
            held: Vec::new(),
        };
        for name in ["objects", PACKS, "refs", "info"] {
            create_directory(&neutral.path.join(name))?;
        }
        neutral.write("HEAD", "ref: refs/heads/none\n")?;
        neutral.write("config", format.configuration())?;

        let common = Tree::open(common)?;
        if let Some(rules) = common.content("info/attributes", MAX_RULES_BYTES)? {
            let held = neutral.link("info/attributes", &rules)?;
            neutral.held.push(held);
        }
        if let Some(ends) = common.content("shallow", MAX_RULES_BYTES)? {
            let is_ids = ends
                .split(|byte| *byte == b'\n')
                .all(|line| line.is_empty() || ObjectId::from_bytes(line).is_some());
            if !is_ids {
                return Err(refused());
            }
            let held = neutral.link("shallow", &ends)?;
            neutral.held.push(held);
        }
        Ok(neutral)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where `git` writes the index that it makes for the read.
    pub fn index(&self) -> PathBuf {
        self.path.join("index")
    }

    /// Where `git` writes the index of the attribute files alone.
    pub fn attribute_index(&self) -> PathBuf {
        self.path.join("attribute-index")
    }

    /// Removes the indexes and the contents, which a read that was dropped halfway has left.
    pub fn clear(&self) -> io::Result<()> {
        for name in [
            "index",
            "index.lock",
            "attribute-index",
            "attribute-index.lock",
        ] {
            match fs::remove_file(self.path.join(name)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        let packs = self.path.join(PACKS);
        fs::remove_dir_all(&packs)?;
        create_directory(&packs)
    }

    /// Lets `git` find the contents of a pack and its index, for as long as both are held.
    pub fn add_pack(&self, [pack, index]: &[MemoryFile; 2]) -> io::Result<()> {
        let name = unique_name()?;
        let place = self.path.join(PACKS);
        symlink(pack.path(), place.join(format!("pack-{name}.pack")))?;
        symlink(index.path(), place.join(format!("pack-{name}.idx")))
    }

    fn link(&self, name: &str, content: &[u8]) -> io::Result<MemoryFile> {
        let file = MemoryFile::new(content)?;
        symlink(file.path(), self.path.join(name))?;
        Ok(file)
    }

    fn write(&self, name: &str, content: &str) -> io::Result<()> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(self.path.join(name))?
            .write_all(content.as_bytes())
    }
}

fn create_directory(path: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(path)
}

/// Removes every neutral directory in `private`.
pub(super) fn sweep(private: &PrivateDirectory) {
    let Ok(names) = private.names() else {
        tracing::warn!("what is left of earlier repository reads cannot be listed");
        return;
    };
    for name in names {
        remove(&private.path().join(name));
    }
}

fn remove(directory: &Path) {
    if let Err(error) = fs::remove_dir_all(directory)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(
            "the directory of a repository read cannot be removed: {}",
            error.kind()
        );
    }
}

fn unique_name() -> io::Result<String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    let mut name = String::from("read-");
    for byte in bytes {
        // Writing to a string does not fail.
        let _ = write!(name, "{byte:02x}");
    }
    Ok(name)
}
