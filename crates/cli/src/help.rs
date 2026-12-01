//! Help texts. They are written for a reader who has never seen this machine's setup and
//! needs to act on what they say: usually a coding agent.

pub(crate) const AFTER_HELP: &str = "\
How it works:
  Your source folder is shared between this machine and a remote one. You read and edit
  files here; offbox runs commands there, in the remote folder that is the same folder as
  the current one (or as -C <DIR>). Which folders are shared, and with which remote side,
  is set in the configuration file. 'offbox doctor' checks the setup.

Examples:
  offbox run cmake --build build -j8
  offbox run -C sub/dir ctest --output-on-failure
  offbox run -c 'make -j8 && ./run-tests'
  offbox path src/main.c

Paths:
  Local paths in the command are sent as remote paths, and remote paths in the output are
  shown as local paths, so a file named in an error message can be opened as it is.
  A path is recognized when it stands on its own or after characters such as '=', ':' or a
  quote. A path glued to an option (-I/abs/include) is not converted: write it relative or
  put a space before it. A path with spaces is converted only up to the first space when the
  two machines write paths differently. --no-path-rewrite turns conversion off.

Exit codes:
  The exit code of the remote command, when it is 0-255.
  1    the remote command ended with a code outside 0-255 (the real code is in the summary)
  128+N the remote command was ended by signal N
  130  the command was cancelled from this side (Ctrl-C)
  125  offbox itself failed: wrong usage, bad configuration, folder not shared, connection
       failed or lost. The message is 'offbox: error[<reason>]: <text>'. The reason is a
       fixed word (not_mounted, connect_failed, no_serve, ...); the text may change.
  After a command that ran, the last line on stderr is 'offbox: exit <code> after <time>;
  log: <file>'. That line is missing when offbox itself failed. The log file holds the
  complete output.

For agents:
  'offbox where' tells whether the current folder is shared, without connecting.
  'offbox skills get use' prints the guide for running commands. 'offbox install' installs
  the skill that points Claude Code, Codex and other agents to it, and a short rule in their
  instruction files; see 'offbox install --help'.

Configuration:
  OFFBOX_CONFIG, or ~/.config/offbox/config.toml (%APPDATA%\\offbox\\config.toml on Windows).
  'offbox target add' writes a target into it and keeps the rest of the file; 'offbox doctor
  --ssh <HOST>' checks a host before it is written down.";

pub(crate) const INSTALL_AFTER_HELP: &str = "\
What is written:
  The skill, for Claude Code and for Codex and other agents:
    ~/.claude/skills/offbox/SKILL.md and ~/.agents/skills/offbox/SKILL.md
  A short rule that has agents run 'offbox where' before they build, test or run a program,
  between a '<!-- offbox:rule:start -->' and a '<!-- offbox:rule:end -->' line, added to:
    ~/.claude/CLAUDE.md, and AGENTS.md in Codex's folder (CODEX_HOME, or ~/.codex)
  With --project, the same below the current folder: .claude/skills, .agents/skills,
  CLAUDE.md and AGENTS.md.

Installing again replaces what offbox wrote before and keeps everything else. A skill file
that offbox did not write is replaced only with --force. The agents' permission settings and
hooks are not touched.";

pub(crate) const RUN_AFTER_HELP: &str = "\
Two ways to give the command:
  offbox run [OPTIONS] PROGRAM [ARG]...
      Each word reaches the program as one argument, exactly as given. Nothing interprets
      pipes, ';' or '&&'. Options of offbox go before PROGRAM; everything from PROGRAM on
      belongs to the command, so 'offbox run git -C sub status' passes -C to git.
  offbox run [OPTIONS] -c TEXT
      TEXT is code in the language of the target's shell (sh, or PowerShell on a Windows
      target). Use this for pipes, several commands, and commands built into the shell.

The command reads an empty standard input. When this command ends, is cancelled, or loses
its connection, every process it started on the remote side is ended.";
