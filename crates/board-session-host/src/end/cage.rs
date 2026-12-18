//! The container of a cage session, and the `podman` that removes it.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

use tokio::process::Command;

const PROGRAM: &str = "podman";
const ANY_EXECUTE_BIT: u32 = 0o111;

/// How long one `podman` call may take.
const PODMAN_TIMEOUT: Duration = Duration::from_secs(15);

/// The environment variable by which agent-cage tells a container the pid of its wrapper.
const WRAPPER_PID_VARIABLE: &str = "AGENT_CAGE_HOST_PID";

/// Prints a container's full id and, when it has it, its `AGENT_CAGE_HOST_PID=<pid>` entry and
/// nothing else of its environment, which holds credentials.
const WRAPPER_PID_FORMAT: &str = "{{.Id}} {{range .Config.Env}}{{if eq (index (split . \"=\") 0) \"AGENT_CAGE_HOST_PID\"}}{{.}}{{end}}{{end}}";

/// How `podman` is run: the caller finds it; ending never reads the environment for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Podman {
    program: PathBuf,
}

impl Podman {
    /// The first executable `podman` in the directories of `search_path` (a `PATH` value), if any.
    #[must_use]
    pub fn find(search_path: Option<&OsStr>) -> Option<Self> {
        std::env::split_paths(search_path?)
            .map(|directory| directory.join(PROGRAM))
            .find(|candidate| is_executable_file(candidate))
            .map(Self::at)
    }

    /// `podman` at this path.
    #[must_use]
    pub fn at(program: PathBuf) -> Self {
        Self { program }
    }

    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }
}

fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|metadata| {
        metadata.is_file() && metadata.permissions().mode() & ANY_EXECUTE_BIT != 0
    })
}

/// Removes by force every container of the cage session whose wrapper is `wrapper_pid`.
pub(super) async fn remove_containers(
    podman: Option<&Podman>,
    wrapper_pid: u32,
) -> Result<(), String> {
    let podman = podman.ok_or_else(|| "podman was not found on PATH".to_owned())?;
    remove_containers_within(podman, wrapper_pid, PODMAN_TIMEOUT).await
}

async fn remove_containers_within(
    podman: &Podman,
    wrapper_pid: u32,
    bound: Duration,
) -> Result<(), String> {
    let calls = Calls {
        program: podman.program(),
        bound,
    };
    for id in containers_of(&calls, wrapper_pid).await? {
        // Removing a container that is already gone succeeds too, so the status of `rm` cannot
        // tell the two cases apart and does not need to.
        calls
            .run(["rm", "--force", "--time", "0", id.as_str()])
            .await?;
    }
    Ok(())
}

/// The ids of the running containers whose wrapper is `wrapper_pid`.
async fn containers_of(calls: &Calls<'_>, wrapper_pid: u32) -> Result<Vec<String>, String> {
    let listing = calls
        .run(["ps", "--no-trunc", "--format", "{{.ID}}"])
        .await?;
    let ids: Vec<&str> = listing
        .lines()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    let environments = calls
        .run(
            ["container", "inspect", "--format", WRAPPER_PID_FORMAT]
                .into_iter()
                .chain(ids),
        )
        .await?;
    Ok(environments
        .lines()
        .filter_map(|line| {
            let (id, entry) = line.split_once(' ')?;
            let pid = entry
                .strip_prefix(WRAPPER_PID_VARIABLE)?
                .strip_prefix('=')?;
            (pid.parse() == Ok(wrapper_pid)).then(|| id.to_owned())
        })
        .collect())
}

/// Runs `podman`, every call bounded.
struct Calls<'a> {
    program: &'a Path,
    bound: Duration,
}

impl Calls<'_> {
    /// Runs `podman` with `arguments`, directly and not through a shell, and returns what it
    /// printed on its standard output.
    async fn run<I, S>(&self, arguments: I) -> Result<String, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = Command::new(self.program);
        command
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let output = tokio::time::timeout(self.bound, command.output())
            .await
            .map_err(|_| {
                format!(
                    "podman did not finish within {} seconds",
                    self.bound.as_secs()
                )
            })?
            .map_err(|error| format!("cannot run podman: {error}"))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(failure(&output))
        }
    }
}

fn failure(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr = stderr.trim();
    if stderr.is_empty() {
        format!("podman failed with {}", output.status)
    } else {
        stderr.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;

    use tempfile::TempDir;

    use super::*;

    fn write_program(directory: &Path, mode: u32) -> PathBuf {
        let path = directory.join(PROGRAM);
        fs::write(&path, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
        path
    }

    #[test]
    fn podman_is_found_in_a_later_directory_of_the_search_path() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let program = write_program(second.path(), 0o755);
        let search_path = std::env::join_paths([first.path(), second.path()]).unwrap();

        let podman = Podman::find(Some(&search_path));

        assert_eq!(podman, Some(Podman::at(program)));
    }

    #[test]
    fn a_podman_that_is_not_executable_is_not_found() {
        let directory = tempfile::tempdir().unwrap();
        write_program(directory.path(), 0o644);

        assert_eq!(Podman::find(Some(directory.path().as_os_str())), None);
    }

    #[test]
    fn a_missing_podman_is_not_found() {
        let directory = tempfile::tempdir().unwrap();

        assert_eq!(Podman::find(Some(directory.path().as_os_str())), None);
    }

    #[test]
    fn without_a_search_path_podman_is_not_found() {
        assert_eq!(Podman::find(None), None);
    }

    const WRAPPER: u32 = 4242;
    const OURS: &str = "aaaa";
    const OTHERS: &str = "bbbb";
    const SIDECAR: &str = "cccc";

    /// What a stand-in `podman` prints and exits with for one subcommand.
    #[derive(Default)]
    struct Reply {
        stdout: String,
        stderr: String,
        status: i32,
    }

    impl Reply {
        fn printing(stdout: &str) -> Self {
            Self {
                stdout: stdout.to_owned(),
                ..Self::default()
            }
        }

        fn failing(stderr: &str, status: i32) -> Self {
            Self {
                stderr: stderr.to_owned(),
                status,
                ..Self::default()
            }
        }
    }

    /// A `podman` that records each call, its arguments separated by tabs, as a line of `calls`
    /// and answers as scripted.
    struct StandIn {
        directory: TempDir,
        podman: Podman,
    }

    impl StandIn {
        fn new(list: &Reply, inspect: &Reply, remove: &Reply) -> Self {
            let directory = tempfile::tempdir().unwrap();
            for (subcommand, reply) in [("ps", list), ("inspect", inspect), ("rm", remove)] {
                let answer = |extension| directory.path().join(format!("{subcommand}.{extension}"));
                fs::write(answer("out"), &reply.stdout).unwrap();
                fs::write(answer("err"), &reply.stderr).unwrap();
                fs::write(answer("status"), reply.status.to_string()).unwrap();
            }
            let program = write_script(
                &directory,
                concat!(
                    "#!/bin/sh\n",
                    "dir=$(dirname \"$0\")\n",
                    "IFS=$(printf '\\t')\n",
                    "printf '%s\\n' \"$*\" >> \"$dir/calls\"\n",
                    "case \"$1 $2\" in\n",
                    "  'ps --no-trunc') name=ps ;;\n",
                    "  'container inspect') name=inspect ;;\n",
                    "  'rm --force') name=rm ;;\n",
                    "  *) echo \"unexpected call: $*\" >&2; exit 64 ;;\n",
                    "esac\n",
                    "cat \"$dir/$name.out\"\n",
                    "cat \"$dir/$name.err\" >&2\n",
                    "exit \"$(cat \"$dir/$name.status\")\"\n",
                ),
            );
            Self {
                directory,
                podman: Podman::at(program),
            }
        }

        fn calls(&self) -> Vec<String> {
            fs::read_to_string(self.directory.path().join("calls"))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }
    }

    fn write_script(directory: &TempDir, script: &str) -> PathBuf {
        let path = directory.path().join(PROGRAM);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn inspect_of_three_containers() -> Reply {
        Reply::printing(&format!(
            "{OTHERS} AGENT_CAGE_HOST_PID=17\n{OURS} AGENT_CAGE_HOST_PID={WRAPPER}\n{SIDECAR} \n"
        ))
    }

    fn list_of_three_containers() -> Reply {
        Reply::printing(&format!("{OTHERS}\n{OURS}\n{SIDECAR}\n"))
    }

    fn lookup_call() -> String {
        ["ps", "--no-trunc", "--format", "{{.ID}}"].join("\t")
    }

    fn inspect_call(ids: &[&str]) -> String {
        ["container", "inspect", "--format", WRAPPER_PID_FORMAT]
            .into_iter()
            .chain(ids.iter().copied())
            .collect::<Vec<_>>()
            .join("\t")
    }

    fn removal_call(id: &str) -> String {
        ["rm", "--force", "--time", "0", id].join("\t")
    }

    #[test]
    fn the_lookup_prints_only_the_wrapper_variable_of_the_environment() {
        assert_eq!(
            WRAPPER_PID_FORMAT,
            r#"{{.Id}} {{range .Config.Env}}{{if eq (index (split . "=") 0) "AGENT_CAGE_HOST_PID"}}{{.}}{{end}}{{end}}"#
        );
    }

    #[tokio::test]
    async fn only_the_container_of_the_wrapper_is_removed() {
        let stand_in = StandIn::new(
            &list_of_three_containers(),
            &inspect_of_three_containers(),
            &Reply::printing(OURS),
        );

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            stand_in.calls(),
            [
                lookup_call(),
                inspect_call(&[OTHERS, OURS, SIDECAR]),
                removal_call(OURS),
            ]
        );
    }

    #[tokio::test]
    async fn every_container_of_the_wrapper_is_removed() {
        let stand_in = StandIn::new(
            &Reply::printing(&format!("{OURS}\n{OTHERS}\n")),
            &Reply::printing(&format!(
                "{OURS} AGENT_CAGE_HOST_PID={WRAPPER}\n{OTHERS} AGENT_CAGE_HOST_PID={WRAPPER}\n"
            )),
            &Reply::default(),
        );

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            &stand_in.calls()[2..],
            [removal_call(OURS), removal_call(OTHERS)]
        );
    }

    #[tokio::test]
    async fn a_pid_is_compared_as_a_whole_number() {
        let stand_in = StandIn::new(
            &Reply::printing(&format!("{OURS}\n{OTHERS}\n")),
            &Reply::printing(&format!(
                "{OURS} AGENT_CAGE_HOST_PID={WRAPPER}0\n{OTHERS} AGENT_CAGE_HOST_PID={}\n",
                WRAPPER / 10
            )),
            &Reply::default(),
        );

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        assert_eq!(result, Ok(()));
        assert_eq!(stand_in.calls().len(), 2);
    }

    #[tokio::test]
    async fn no_container_of_the_wrapper_means_nothing_to_remove() {
        let stand_in = StandIn::new(
            &list_of_three_containers(),
            &Reply::printing(&format!(
                "{OTHERS} AGENT_CAGE_HOST_PID=17\n{OURS} AGENT_CAGE_HOST_PID=18\n{SIDECAR} \n"
            )),
            &Reply::default(),
        );

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            stand_in.calls(),
            [lookup_call(), inspect_call(&[OTHERS, OURS, SIDECAR])]
        );
    }

    #[tokio::test]
    async fn without_running_containers_nothing_is_inspected() {
        let stand_in = StandIn::new(&Reply::default(), &Reply::default(), &Reply::default());

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        assert_eq!(result, Ok(()));
        assert_eq!(stand_in.calls(), [lookup_call()]);
    }

    #[tokio::test]
    async fn removing_a_container_that_is_already_gone_succeeds() {
        let stand_in = StandIn::new(
            &list_of_three_containers(),
            &inspect_of_three_containers(),
            &Reply::default(),
        );

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        assert_eq!(result, Ok(()));
        assert_eq!(stand_in.calls().last(), Some(&removal_call(OURS)));
    }

    #[tokio::test]
    async fn a_failed_removal_reports_what_podman_said() {
        let stand_in = StandIn::new(
            &list_of_three_containers(),
            &inspect_of_three_containers(),
            &Reply::failing("Error: cannot remove container: busy\n", 125),
        );

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        assert_eq!(
            result,
            Err("Error: cannot remove container: busy".to_owned())
        );
    }

    #[tokio::test]
    async fn a_failed_lookup_reports_what_podman_said_and_removes_nothing() {
        let stand_in = StandIn::new(
            &Reply::failing("Error: storage is broken", 125),
            &Reply::default(),
            &Reply::default(),
        );

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        assert_eq!(result, Err("Error: storage is broken".to_owned()));
        assert_eq!(stand_in.calls(), [lookup_call()]);
    }

    #[tokio::test]
    async fn a_failed_inspection_reports_what_podman_said_and_removes_nothing() {
        let stand_in = StandIn::new(
            &list_of_three_containers(),
            &Reply::failing("Error: no such container \"aaaa\"", 125),
            &Reply::default(),
        );

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        assert_eq!(result, Err("Error: no such container \"aaaa\"".to_owned()));
        assert_eq!(stand_in.calls().len(), 2);
    }

    #[tokio::test]
    async fn a_failure_without_a_message_reports_the_status() {
        let stand_in = StandIn::new(&Reply::failing("", 3), &Reply::default(), &Reply::default());

        let result = remove_containers(Some(&stand_in.podman), WRAPPER).await;

        let reason = result.unwrap_err();
        assert!(reason.contains("exit status: 3"), "{reason}");
    }

    #[tokio::test]
    async fn a_missing_podman_is_reported() {
        let result = remove_containers(None, WRAPPER).await;

        assert_eq!(result, Err("podman was not found on PATH".to_owned()));
    }

    #[tokio::test]
    async fn a_podman_that_cannot_run_is_reported() {
        let directory = tempfile::tempdir().unwrap();
        let podman = Podman::at(directory.path().join("missing"));

        let reason = remove_containers(Some(&podman), WRAPPER).await.unwrap_err();

        assert!(reason.starts_with("cannot run podman: "), "{reason}");
    }

    #[tokio::test]
    async fn a_podman_that_takes_too_long_is_given_up_on() {
        let directory = tempfile::tempdir().unwrap();
        let podman = Podman::at(write_script(&directory, "#!/bin/sh\nexec sleep 30\n"));

        let reason = remove_containers_within(&podman, WRAPPER, Duration::from_millis(200))
            .await
            .unwrap_err();

        assert!(
            reason.starts_with("podman did not finish within "),
            "{reason}"
        );
    }
}
