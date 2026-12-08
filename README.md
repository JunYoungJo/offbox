<div align="center">

# offbox — Remote Commands for Local Coding Agents

**Edit here. Build there.**

A CLI that lets a coding agent on your own machine run build, test and run commands on a remote machine that shares the source folder.<br />
The agent, its settings and its credentials stay local. Commands come back with local paths, the remote exit code, and nothing left running.

[Get started](#getting-started) · [For agents](#for-agents) · [How it works](#how-it-works) · [Platform status](#platform-status) · [한국어](README.ko.md)

![Status](https://img.shields.io/badge/status-in%20development-c0851a)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Linux%20%C2%B7%20Windows-lightgrey)
![Agents](https://img.shields.io/badge/agents-Claude%20Code%20%C2%B7%20Codex-5a67d8)

</div>

```console
$ cd /Volumes/src/proj
$ offbox run make test
cc -Wall -Werror -o app /Volumes/src/proj/src/main.c
/Volumes/src/proj/src/main.c:7:9: error: use of undeclared identifier 'totl'
make: *** [app] Error 1
offbox: exit 2 after 1s; log: /Users/me/Library/Logs/offbox/20261130-055019-91906.log
```

<sub>An example. The compiler ran on the remote machine, where the folder is `/srv/src/proj`; the path in the error is the local one, and `2` is make's exit code.</sub>

## Why offbox?

A coding agent works best on your own machine: that is where its settings, its sign-in and your editor are. The compiler, the GPU or the licensed toolchain is often somewhere else. Running the agent's commands over plain `ssh` almost works, and fails in ways an agent cannot see: quoting is parsed twice, error messages name paths that do not exist locally, the exit code is the wrong one, and a cancelled build keeps running on the server.

offbox is for a setup where both machines see one source folder. The agent reads and edits files locally; offbox runs the commands remotely and makes the result usable.

- **The agent stays on your machine** — Nothing about the agent moves to the remote side: no install of the agent there, no API keys there. Only the commands go.
- **Results an agent can act on** — Paths in the output are local paths, the exit code is the remote command's, and offbox's own failures carry a fixed reason word ([exit codes](#exit-codes)).
- **Nothing left behind** — When a command ends, is cancelled, or loses its connection, every process it started on the remote side is ended.

## Features

- **Runs in the matching folder** — `offbox run` starts the command in the remote folder that is the same folder as the current one. `-C <dir>` picks another.
- **Arguments arrive unchanged** — `offbox run git commit -m "a b"` passes each word as one argument. Shell code is explicit: `offbox run -c 'make && ./run-tests'`.
- **Paths converted both ways** — Local paths in the command become remote paths; remote paths in the output become local ones. Windows and POSIX path formats are converted into each other.
- **One process tree per command** — A process group on Unix and a Job Object on Windows hold everything the command starts, so all of it is ended at once. 20 seconds of silence from your machine counts as a lost connection.
- **The complete output in a log** — The last line on stderr names a log file, so an agent can read the part its tool cut off.
- **Any reachable target** — A target is "a command that starts `offbox serve` over there": `ssh` by default, `docker exec -i` for a container, anything that connects standard input and output.
- **A skill and a rule for agents** — `offbox install` adds a short skill and a short rule for Claude Code, Codex and other agents, so that they check `offbox where` before they build. See [For agents](#for-agents).
- **`offbox where`** — Tells whether a folder is shared and which target it belongs to, without connecting.
- **`offbox doctor`** — Checks the connection, both roots of each mount, that the two roots really are one folder, and that the shell passes exit codes on.
- **Works inside an agent's sandbox** — A blocked network is reported as `connect_failed`, not as a missing installation, and the log falls back to the temporary folder when the usual one cannot be written.

## How it works

```text
offbox run make test                       (current folder: /Volumes/src/proj)
  → finds the mount that contains the folder, and the same folder on the remote side
  → starts the target's connect command:   ssh build-server offbox serve
  → the remote offbox starts the command in /srv/src/proj and supervises its process tree
  → output is relayed as it is produced; remote paths are rewritten to local paths
  → the remote exit code becomes offbox's exit code; the last stderr line names the log
```

The same program runs on both machines. The remote side opens no port: it talks over the standard input and output of the connect command, so it can do nothing that the account behind that command could not already do. Each run checks that the connection passes bytes through unchanged and that both sides speak the same protocol version.

offbox does not copy or synchronize files. Sharing the folder is set up outside offbox, and `offbox doctor` verifies it.

## Getting started

offbox is an early-stage project. There are no published builds yet; install from source.

### Requirements

- One folder that both machines can see: an SMB or NFS share, sshfs, or a container bind mount.
- For an ssh target: key-based login to the remote machine, and an ssh client on this one.
- The same version of offbox on both machines.
- For building: stable Rust.

### Install

On **both** machines:

```sh
cargo install --locked --git https://github.com/JunYoungJo/offbox offbox
```

From a checkout of this repository, `cargo install --path crates/cli` installs the same program.

The remote machine must find `offbox` in a non-interactive session. If it does not, give the full path as `remote_bin` in the configuration.

On Windows with Git Bash, copy [`packaging/windows/offbox`](packaging/windows/offbox) next to `offbox.exe`. Git Bash rewrites arguments such as `/c` before starting a Windows program; the script turns that off.

### Configure

The configuration file is `~/.config/offbox/config.toml`, `%APPDATA%\offbox\config.toml` on Windows, or the file named by `OFFBOX_CONFIG`. A target reached with ssh can be written with a command, which keeps the rest of the file:

```sh
offbox doctor --ssh build-server    # can this machine log in, and does the remote side run the same offbox?
offbox target add build --ssh build-server --local /Volumes/src --remote /srv/src
offbox target list
offbox target remove build
```

The same target written by hand:

```toml
[targets.build]
ssh = "build-server"            # a Host from your ssh configuration, or user@host

[[targets.build.mounts]]
local = "/Volumes/src"          # the folder as this machine sees it
remote = "/srv/src"             # the same folder as the remote machine sees it
```

A Windows remote, and a container reached without ssh:

```toml
[targets.winbuild]
ssh = "win-server"
shell = "powershell"            # optional; default: powershell on Windows, sh elsewhere

[targets.winbuild.env]
MSBUILDDISABLENODEREUSE = "1"

[[targets.winbuild.mounts]]
local = 'Z:\'
remote = 'D:\src'

[targets.sandbox]
connect = ["docker", "exec", "-i", "dev", "offbox", "serve"]
shell = { name = "bash", login = true }

[[targets.sandbox.mounts]]
local = "/Users/me/work/proj"
remote = "/workspace"
```

### Check

```console
$ offbox doctor
ok   build: connected; the remote side runs offbox 0.1.0 on Linux x86_64
ok   build: /Volumes/src and /srv/src are the same folder
ok   build: the shell sh passes exit codes on
```

A line that fails names the reason, for example `FAIL[not_same_folder] ...` or `FAIL[local_root_missing] ...`. `offbox doctor --json` prints the same findings as one JSON object.

### Run

```sh
offbox run cmake --build build -j8          # words: each reaches the program unchanged
offbox run -C sub/dir ctest                 # run in another shared folder
offbox run -c 'make -j8 && ./run-tests'     # code of the target's shell
offbox where                                # is this folder shared, and with which target?
offbox path src/main.c                      # the remote path of a local file
```

`offbox --help` and `offbox run --help` describe the path rules and exit codes in full.

## For agents

```sh
offbox install              # the skill and the rule, in the home folder
offbox install --project    # into the current project instead
offbox uninstall            # removes what offbox install wrote
```

What `offbox install` writes:

| | Claude Code | Codex and other agents |
| --- | --- | --- |
| The skill | `~/.claude/skills/offbox/SKILL.md` | `~/.agents/skills/offbox/SKILL.md` |
| The rule | `~/.claude/CLAUDE.md` | `AGENTS.md` in Codex's folder (`CODEX_HOME`, or `~/.codex`) |

- **The skill** is a short file: it says when offbox applies, the rules that always hold while it is in use, and tells the agent to read the guide from the program. The guide is printed by the installed program, so it always matches the installed version.
- **The rule** is a few lines between `<!-- offbox:rule:start -->` and `<!-- offbox:rule:end -->`. It tells the agent to run `offbox where` before it builds, tests or runs a program in a folder, and to go through `offbox run` when the folder is shared. An agent therefore needs no hint from you to work remotely in a shared folder. With no configuration file, `offbox where` answers "not shared", so the rule does no harm before offbox is set up.
- **Then ask the agent to set offbox up.** The skill points it to the setup guide:

```sh
offbox skills get use             # running commands and acting on the result
offbox skills get setup           # setting up a new pair of machines, step by step
```

- **Only what offbox wrote is replaced or removed.** The rest of an instruction file stays. A skill file that offbox did not write is replaced only with `--force`.
- **The agents' permission settings and hooks are yours.** offbox does not add allow rules or hooks; add them yourself if you want `offbox` commands to run without asking.
- **Setup is a procedure, not a command.** The setup guide lists the steps, who does each one (the agent or you), and the check after each. Steps that need administrator rights or a password are yours.
- **Sandboxed agents need network access for `offbox run`**, because it starts ssh. Codex blocks the network by default; the failure is reported as `connect_failed`.
- **Without the skill** an agent that is told to use offbox can work from `offbox --help`.

In trial runs of one build-fixing task, with the skill installed in the project and no mention of offbox in the project notes, Claude Code (Sonnet) and Codex (gpt-6.2-sol) both found the skill, checked `offbox where`, and built through `offbox run`. With a broken share, Claude Code stopped and reported instead of building locally. These were single runs, not a benchmark.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0–255 | The remote command's exit code |
| 1 | The remote command ended with a code outside 0–255; the summary line shows the real one |
| 128+N | The remote command was ended by signal N |
| 130 | Cancelled from this side |
| 125 | offbox itself failed; see `offbox: error[<reason>]` |

After a command that ran, the last line on stderr is `offbox: exit <code> after <time>; log: <file>`. That line is missing when offbox itself failed.

| Reason | Meaning |
| --- | --- |
| `usage` | The command line is wrong |
| `not_mounted` | The folder is not inside a shared folder |
| `unknown_target`, `ambiguous_target` | The target must be chosen with `-t` |
| `connect_failed` | The remote side was not reached; in a sandbox, the network is blocked |
| `no_serve`, `version_mismatch` | offbox is missing on the remote side, or a different version |
| `remote_folder_missing` | The remote root of the mount does not exist |
| `connection_lost` | The connection ended while the command ran; its processes were ended |
| `config_missing`, `config_invalid` | The configuration file |

## Known limits

- A path glued to an option (`-I/abs/include`) is not converted. Put a space before it or use a relative path.
- When the two machines write paths differently, a path with spaces is converted only up to the first space.
- The remote command reads an empty standard input.
- A process that deliberately leaves its session (a daemon) is not ended with the command.
- A laptop that goes to sleep stops answering; the remote side ends the command after 20 seconds of silence.
- A server or watcher cannot be left running through offbox.

## Platform status

| Platform | Checked | Not checked |
| --- | --- | --- |
| macOS | All automated tests on a development machine, including the tests that go through a real `sshd`; trial runs with Claude Code and Codex | A remote machine other than the local one; a real network share |
| Linux | All automated tests on GitHub Actions (`ubuntu-latest`), including the tests that go through a real `sshd` | A real network share; agents |
| Windows | All automated tests on GitHub Actions (`windows-latest`): Job Objects ending a process tree, program lookup for `.cmd` files, PowerShell scripts with their exit code and UTF-8 output, `doctor`. Use between two Windows machines: a Windows remote, an SMB share mapped to a drive letter, Claude Code and Codex | The Git Bash script |

Every automated test runs with both sides on one machine. Use across two machines is checked only between two Windows machines. Combinations of different systems (for example a Windows machine with a macOS remote) are covered only by the path conversion tests.

## Development

```sh
cargo test --workspace
cargo test -p offbox --test ssh_unix -- --ignored    # starts its own sshd on 127.0.0.1
cargo clippy --workspace --all-targets -- -D warnings
```

The ssh tests create their own keys and never touch your ssh files. Automated tests call no model.

| Path | Responsibility |
| --- | --- |
| `crates/pathmap/` | Path formats, mounts, path conversion in whole paths and in text |
| `crates/protocol/` | Messages and framing between the two sides |
| `crates/shell/` | How a command is handed to sh or PowerShell |
| `crates/supervise/` | Starting and ending a process tree; the only crate with OS-specific and `unsafe` code |
| `crates/server/` | `offbox serve` |
| `crates/client/` | Configuration, target selection, connection, output, doctor |
| `crates/cli/` | The `offbox` program and the skill texts (`crates/cli/skills/`) |
| `crates/testkit/` | Helpers shared by tests; not part of the product |

## Documentation

- [한국어 소개와 시작하기](README.ko.md)
- `offbox --help` and `offbox <command> --help` — the path rules, the exit codes and every option
- `offbox skills get use` and `offbox skills get setup` — the guides agents read: running commands, and setting up a new pair of machines

## License

[MIT](LICENSE) © 2026 JunYoungJo
