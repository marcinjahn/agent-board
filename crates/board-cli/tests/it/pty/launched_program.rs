//! What the launcher adds to the arguments of `claude` and `claude-cage`, seen from the stand-ins:
//! every session is given the hook set, and a test's script and its recorded arguments are free of
//! it.

use serde_json::Value;

use super::Location;

/// The exit status of a stand-in that was not given the hook set.
pub const NO_HOOK_SET_EXIT: i32 = 97;

/// What stands in the place of `claude`: it takes the launcher's own arguments, which come first,
/// and becomes the script of the test. Like [`IN_PLACE_OF_CAGE`] it uses no other program, so it
/// works on a `PATH` that holds nothing but stand-ins.
const IN_PLACE_OF_CLAUDE: &str = r#"#!/bin/sh
settings=
if [ $# -ge 2 ] && [ "$1" = --settings ]; then
  settings=$2
  shift 2
fi
"#;
/// What stands in the place of `claude-cage`: the same, where the launcher's own arguments are
/// the first of those for `claude`, behind the first `--`. The loop moves every argument it keeps
/// to the end, so that they are in order again once all have had their turn.
const IN_PLACE_OF_CAGE: &str = r#"#!/bin/sh
settings=
separated=
left=$#
while [ "$left" -gt 0 ]; do
  if [ "$separated" = now ] && [ "$left" -ge 2 ] && [ "$1" = --settings ]; then
    settings=$2
    shift 2
    left=$((left - 2))
    separated=before
    continue
  fi
  if [ -n "$separated" ]; then
    separated=before
  elif [ "$1" = -- ]; then
    separated=now
  fi
  set -- "$@" "$1"
  shift
  left=$((left - 1))
done
"#;
/// How both go on. The process ID stays the same, which leads the script to its settings.
const BECOME_THE_SCRIPT: &str = r#"case $settings in
  *'"hooks":'*) ;;
  *)
    printf '%s: the launcher gave no hook set\n' "${0##*/}" >&2
    exit 97 ;;
esac
printf '%s\n' "$settings" >"${0%/*}/given/settings.$$"
exec "${0%/*}/given/${0##*/}" "$@"
"#;

/// Shell functions for the script of a stand-in: `start_session <session id>` runs the command
/// the hook set has for `SessionStart` as Claude Code does on the host, and `start_session_in_cage`
/// as it does inside a cage whose wrapper is the stand-in. The latter does not wait for the command,
/// which runs in a process tree of its own, so that no `claude` above the test run is taken for the
/// session's. The command finds `setsid`, which starts the session's lifeline, on the system's
/// directories, which a test's `PATH` may lack. After `start_session`, `send_event <hook input>`
/// runs the same command for a further event.
pub const START_SESSION: &str = r#"read_start_command() {
  IFS= read -r settings <"${0%/*}/settings.$$"
  start_command=${settings#*'"SessionStart":[{"hooks":[{"type":"command","command":"'}
  start_command=${start_command%%'","timeout":'*}
  case $start_command in
    "$settings" | *\\* | *'"'*)
      printf 'no plain command for SessionStart: %s\n' "$settings" >&2
      exit 97 ;;
  esac
}
start_input() {
  printf '{"session_id":"%s","cwd":"%s","hook_event_name":"SessionStart","source":"startup"}' \
    "$1" "$(pwd -P)"
}
start_session() {
  read_start_command
  start_input "$1" | PATH="$PATH:/usr/bin:/bin" /bin/sh -c "$start_command"
}
send_event() {
  printf '%s' "$1" | PATH="$PATH:/usr/bin:/bin" /bin/sh -c "$start_command"
}
start_session_in_cage() {
  read_start_command
  start_input "$1" |
    PATH="$PATH:/usr/bin:/bin" CLAUDE_PID=$$ AGENT_CAGE=1 AGENT_CAGE_HOST_PID=$$ \
      /usr/bin/setsid -f /bin/sh -c "$start_command"
}
"#;

/// The program that takes the launcher's own arguments in the place of `name`, if the launcher
/// gives that program any.
pub(super) fn in_place_of(name: &str) -> Option<String> {
    let takes_settings = match name {
        "claude" => IN_PLACE_OF_CLAUDE,
        "claude-cage" => IN_PLACE_OF_CAGE,
        _ => return None,
    };
    Some(format!("{takes_settings}{BECOME_THE_SCRIPT}"))
}

/// The recorded arguments of a launched program, with the launcher's own taken out.
#[derive(Debug, PartialEq)]
pub struct LaunchedArguments {
    /// What the test gave the program, and the `--` the launcher ends the options of a cage with
    /// when the test did not.
    pub own: Vec<String>,
    /// The settings the launcher gave the program, which hold the hook set.
    pub settings: Value,
}

impl LaunchedArguments {
    /// Takes the launcher's own arguments out of `recorded`, which a program in `location` was
    /// started with. Fails when they are not where the launcher puts them.
    pub fn of(location: Location, recorded: &[String]) -> Result<Self, String> {
        let place = match location {
            Location::Host => Some(0),
            Location::Cage => recorded
                .iter()
                .position(|argument| argument == "--")
                .map(|separator| separator + 1),
        };
        let missing = || {
            format!(
                "no hook set among the arguments of a program with the location {}: {recorded:?}",
                location.text()
            )
        };
        let place = place.ok_or_else(missing)?;
        let (before, rest) = recorded.split_at(place);
        let [option, settings, after @ ..] = rest else {
            return Err(missing());
        };
        let settings: Value = serde_json::from_str(settings).map_err(|_| missing())?;
        if option != "--settings" || !settings["hooks"].is_object() {
            return Err(missing());
        }
        Ok(Self {
            own: [before, after].concat(),
            settings,
        })
    }
}
