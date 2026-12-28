//! How much is read and told for one answer.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// How many bytes of JSON one answer has (default 1 MB).
    pub answer_bytes: usize,
    /// How many files one list has (default 2,000).
    pub files: usize,
    /// How many diffs `git` is asked for in one answer (default 200).
    pub diff_calls: usize,
    /// How many new files are read for one answer (default 2,000).
    pub new_files: usize,
    /// How many bytes of new files are read for one answer (default 16 MiB).
    pub new_bytes: usize,
    /// How many commits the range of a phase has (default 200). One with more is taken to have a
    /// wrong base.
    pub commits: usize,
    /// How many contents of denied files that are gone are compared with what is shown (default
    /// 50), and how many bytes of them (default 1 MiB). With more, no diff is shown.
    pub gone_files: usize,
    pub gone_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            answer_bytes: 1_000_000,
            files: 2_000,
            diff_calls: 200,
            new_files: 2_000,
            new_bytes: 16 << 20,
            commits: 200,
            gone_files: 50,
            gone_bytes: 1 << 20,
        }
    }
}
