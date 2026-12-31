# Settings

Settings are environment variables. They go into the environment file
`~/.config/agent-board/agent-board.env` (under `$XDG_CONFIG_HOME` when it is set); then run
`systemctl --user restart agent-board.service`. The server reads them when it starts, and an empty
value of a setting of starting a session counts as unset. A new environment file from `install` lists
settings commented out, and an existing file is never overwritten.

## The server

| Setting                    | Default                      | What it says                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| -------------------------- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `AGENT_BOARD_PORT`         | `7433`                       | The port the board listens on.                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `AGENT_BOARD_STATE`        | `~/.claude/agent-board`      | The state directory.                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `AGENT_BOARD_RUNTIME_DIR`  | `$XDG_RUNTIME_DIR`           | The directory that holds the control-socket directory `agent-board`.                                                                                                                                                                                                                                                                                                                                                                                                          |
| `AGENT_BOARD_SERVICE`      | `agent-board.service`        | Names the service. A process with its own `AGENT_BOARD_STATE` or `AGENT_BOARD_PORT` and no `AGENT_BOARD_SERVICE` never starts, stops or restarts a service (see [The board service](updating.md#the-board-service)).                                                                                                                                                                                                                                                          |
| `AGENT_BOARD_PROJECTS_DIR` | `~/.claude/projects`         | Claude Code's projects directory, where the board looks for [session titles](sessions.md#session-titles). The service unit does not change.                                                                                                                                                                                                                                                                                                                                   |
| `AGENT_BOARD_PRIVATE_DIR`  | `~/.local/state/agent-board` | The absolute path of the private directory, with the push key, the subscriptions, their switches for reports and the list of paired devices. A server with its own `AGENT_BOARD_STATE` needs its own for push notifications and pairing: without it push notifications stay off, the routes of paired devices answer 409 naming the variable, and the working files of [a task's changes](initiatives.md#the-changes-of-tasks-and-phases) cannot be read (commits still are). |

## Network

See [Phone, network and pairing](phone-and-network.md).

| Setting                              | Default                | What it says                                                                                                                                                                                                |
| ------------------------------------ | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `AGENT_BOARD_LISTEN_ADDRESSES`       | None: `127.0.0.1` only | Extra IP addresses to listen on, separated by commas or spaces.                                                                                                                                             |
| `AGENT_BOARD_HOST_NAMES`             | None                   | Extra names the board may be opened under. The machine's own name and `<name>.local` are accepted without being listed.                                                                                     |
| `AGENT_BOARD_HTTPS_ADDRESS`          | None                   | The `https://<host>[:port]/` that phones open, trailing slash included. See [Over tailscale serve](phone-and-network.md#over-tailscale-serve).                                                              |
| `AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES` | Off                    | `1`, `true` or `yes` lift [the refusal of public addresses](phone-and-network.md#address-classes-and-the-public-address-refusal); `0`, `false`, `no` or no value keep it; any other value stops the server. |

## Sessions and the page

| Setting                     | Default | What it says                                                                                                                                                                                                                                                                                                                                                                                         |
| --------------------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `AGENT_BOARD_PR_COMMANDS`   | Empty   | Further commands that [open pull requests](items.md#pull-requests-opened-by-another-command). `install` does not add it to the file.                                                                                                                                                                                                                                                                 |
| `AGENT_BOARD_TAG_EDGE`      | On      | The [tag edge in a terminal](sessions.md#the-tag-edge-in-a-terminal). `0`, `false` or `no` switches it off: after a restart no session is given its tag to draw, and the page keeps showing the tags. `1`, `true` and `yes` leave it on; any other value stops the server.                                                                                                                           |
| `AGENT_BOARD_TASK_ACTIVITY` | `full`  | `full` keeps the paths of edited files and the command text for the timeline of an initiative's task. `off` drops both as they arrive, keeps no timeline file and removes those there are; it also switches [the changes of tasks and phases](initiatives.md#the-changes-of-tasks-and-phases) off, and a phase's row no longer says that nothing has worked on it. Any other value stops the server. |
| `AGENT_BOARD_CHANGES_DENY`  | None    | More files whose content those changes never show, as name patterns with `*`, separated by commas, such as `*.vault,private/`. It only adds to the deny list. A pattern that ends in `/` names a directory; a `/` anywhere else stops the server.                                                                                                                                                    |

## Starting a session from the page

Details: [Settings of starting a session](starting-sessions.md#settings-of-starting-a-session).

| Setting                       | Default                                                       | What it says                                                                                                                                                     |
| ----------------------------- | ------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `AGENT_BOARD_TERMINAL`        | `alacritty -e`                                                | The terminal command; the launcher's words are appended to it.                                                                                                   |
| `AGENT_BOARD_WINDOW_MANAGER`  | `umbriel` when the desktop has `UMBRIEL_SOCKET`, else `plain` | `umbriel` or `plain`. Any other value stops the server.                                                                                                          |
| `AGENT_BOARD_SESSION_OUTPUT`  | The focused monitor                                           | The monitor the window opens on, by connector name or identity.                                                                                                  |
| `AGENT_BOARD_CAGE_WORK_ROOTS` | `~/code`                                                      | The directories a cage reaches without `--mount-cwd`, separated by commas or whitespace.                                                                         |
| `AGENT_BOARD_START_WINDOW`    | On                                                            | Whether a start from the page opens a terminal window when its request does not say. `1`, `true`, `yes`, `0`, `false` or `no`; any other value stops the server. |

## Deploys

Details: [Settings of the deploys](deploys.md#settings-of-the-deploys). A wrong value of a hub's
directory, location, mode, model or window, or of `AGENT_BOARD_DEPLOY_FOLLOW`, stops the server.

| Setting                            | Default                 | What it says                                                                             |
| ---------------------------------- | ----------------------- | ---------------------------------------------------------------------------------------- |
| `AGENT_BOARD_DEPLOY_OWNERS`        | None                    | The GitHub owners, separated by commas, whose pull requests can be deployed.             |
| `AGENT_BOARD_DEPLOY_HUB_DIRECTORY` | None: no hub is started | The directory a hub is started in, absolute or from `~`.                                 |
| `AGENT_BOARD_DEPLOY_HUB_LOCATION`  | `cage`                  | `cage` or `host`.                                                                        |
| `AGENT_BOARD_DEPLOY_HUB_MODE`      | `auto`                  | The mode of its cage: `auto`, `default`, `accept-edits`, `plan`, `dont-ask` or `bypass`. |
| `AGENT_BOARD_DEPLOY_HUB_MODEL`     | Claude Code's own       | The model of a hub the board starts, as `claude --model` takes it.                       |
| `AGENT_BOARD_DEPLOY_HUB_PROMPT`    | `/deploy-hub`           | Its first prompt.                                                                        |
| `AGENT_BOARD_DEPLOY_HUB_WINDOW`    | `off`                   | `on` or `off`: whether it opens in a window, whatever `AGENT_BOARD_START_WINDOW` says.   |
| `AGENT_BOARD_DEPLOY_FOLLOW`        | `1`                     | `1` or `0`: whether the deployments of the queue are followed on GitHub.                 |

## Push notifications

See [Notifications and push](notifications.md). A value other than those named stops the server.

| Setting                          | Default | What it says                                                                                      |
| -------------------------------- | ------- | ------------------------------------------------------------------------------------------------- |
| `AGENT_BOARD_PUSH_NOTIFICATIONS` | Off     | `1`, `true` or `yes` turns push notifications on; `0`, `false`, `no` or no value leaves them off. |
| `AGENT_BOARD_AWAY_AFTER_SECONDS` | `120`   | After how many seconds without input you count as away: a whole number from 1 to 86400.           |

## Usage of Claude subscriptions

See [Usage and this PC](usage.md).

| Setting                             | Default | What it says                                                                                                                                                                                                     |
| ----------------------------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `AGENT_BOARD_USAGE`                 | Off     | `1`, `true` or `yes` turns reading the usage on; `0`, `false`, `no` or no value leaves it off; any other value stops the server.                                                                                 |
| `AGENT_BOARD_USAGE_COMMAND`         | `cswap` | The program that reports the usage: an absolute path, or a name looked up on the server's `PATH`.                                                                                                                |
| `AGENT_BOARD_USAGE_REFRESH_MINUTES` | `5`     | The minutes from one reading to the next, a whole number, at least 4. A number under 4 is taken as 4 and anything else that is not a whole number as 5; with usage on, the log says so.                          |
| `AGENT_BOARD_USAGE_WARN_PERCENT`    | `80`    | From which used share the page shows a subscription as [nearly used up](usage.md#nearly-used-up-and-used-up): a whole number from 1 to 100, without `%`. Any other value stops the server, with usage on or off. |
