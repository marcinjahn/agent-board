//! The stand-in `podman` that records its calls, for the tests that end a session in a cage.

use std::path::Path;

use super::path_arg;

/// The container of the session, and one of another cage, as `podman ps` lists them.
const OURS: &str = "4ea9121ef132feaf46d5ecdfb946fe96226629532d194a93678d41ace4577e79";
const OTHERS: &str = "ceee7ec02869fd01d9b3aa17b000ba35ccb507a2ce03a924cca1b81bd8fa21ed";
/// The wrapper of the other cage, which is no process of the test's.
const OTHER_WRAPPER: u32 = 1;
/// The one argument that makes `podman container inspect` print a container's id and its
/// `AGENT_CAGE_HOST_PID` entry, and nothing else of its environment.
const INSPECT_FORMAT: &str = r#"{{.Id}} {{range .Config.Env}}{{if eq (index (split . "=") 0) "AGENT_CAGE_HOST_PID"}}{{.}}{{end}}{{end}}"#;
/// What the stand-in `podman` prints on standard error when it fails to remove a container.
pub const REMOVAL_FAILURE: &str = "Error: cannot remove container: permission denied";

/// What the stand-in `podman` answers to the lookup of the session's container.
#[derive(Clone, Copy)]
pub enum Lookup {
    /// The container of the session, and one of another cage.
    Finds,
    /// No container is running.
    FindsNothing,
}

/// What the stand-in `podman` does when asked to remove a container.
#[derive(Clone, Copy)]
pub enum Removal {
    /// Prints the container's id and succeeds.
    Succeeds,
    /// Prints nothing and succeeds, as for a container that is already gone.
    ContainerGone,
    Fails,
}

/// A `podman` that appends each call, its arguments separated by tabs, as a line of `calls` in
/// `reports`, and answers as scripted. A removal also records whether the session's wrapper still
/// runs at that moment, as the line `alive` or `gone`.
pub fn podman_stand_in(reports: &Path, lookup: Lookup, removal: Removal) -> String {
    let reports = path_arg(reports);
    let listing = match lookup {
        Lookup::Finds => format!("printf '%s\\n' {OTHERS} {OURS}"),
        Lookup::FindsNothing => ":".to_owned(),
    };
    let removal = match removal {
        Removal::Succeeds => "printf '%s\\n' \"$5\"",
        Removal::ContainerGone => ":",
        Removal::Fails => &format!("echo '{REMOVAL_FAILURE}' >&2; exit 125"),
    };
    format!(
        "#!/bin/sh\n\
         reports='{reports}'\n\
         wrapper=$(cat \"$reports/pid\")\n\
         IFS=$(printf '\\t')\n\
         printf '%s\\n' \"$*\" >>\"$reports/calls\"\n\
         case \"$1\" in\n\
           ps) {listing} ;;\n\
           container)\n\
             printf '%s\\n' '{OTHERS} AGENT_CAGE_HOST_PID={OTHER_WRAPPER}' \\\n\
               \"{OURS} AGENT_CAGE_HOST_PID=$wrapper\" ;;\n\
           rm)\n\
             if kill -0 \"$wrapper\" 2>/dev/null; then echo alive; else echo gone; fi \\\n\
               >>\"$reports/calls\"\n\
             {removal} ;;\n\
           *) echo \"unexpected call: $*\" >&2; exit 64 ;;\n\
         esac\n"
    )
}

pub fn call(arguments: &[&str]) -> String {
    arguments.join("\t")
}

/// The lookup, the removal of the session's container only, and the wrapper still alive when the
/// removal was asked for.
pub fn lookup_and_removal() -> Vec<String> {
    vec![
        call(&["ps", "--no-trunc", "--format", "{{.ID}}"]),
        call(&[
            "container",
            "inspect",
            "--format",
            INSPECT_FORMAT,
            OTHERS,
            OURS,
        ]),
        call(&["rm", "--force", "--time", "0", OURS]),
        "alive".to_owned(),
    ]
}
