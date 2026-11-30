# Using offbox

offbox runs a command on a remote machine, in the remote folder that is the same folder as the
current one. The folder is shared: read and edit files here with your normal tools. Paths in the
command's output are already paths on this machine.

## 1. Check that the folder is shared

```bash
offbox where
```

- Exit code 0: the folder is shared. The output names the target and its shell. Go on.
- Exit code 1: the folder is not shared. offbox does not apply here; work on this machine.

## 2. Run the command

A program with its arguments, each passed on exactly as written:

```bash
offbox run cmake --build build -j8
```

Shell code, for pipes, several commands, or a command built into the shell. The target's shell
runs it, so write it in that shell's language (`offbox where` shows which):

```bash
offbox run -c 'make -j8 && ./run-tests'
```

Options of offbox go before the program name. `-C <dir>` runs in another shared folder.

## 3. Read the result

- The exit code of `offbox run` is the exit code of the remote command.
- The last line on stderr is `offbox: exit <code> after <time>; log: <file>`. The log file holds
  the complete output.
- Do not pipe `offbox run` into `head`, `tail` or `grep`. A pipe replaces the exit code, and
  `head` ends the remote command early. To see part of a long output, read the log file.

## 4. When offbox itself fails

Exit code 125 with a line `offbox: error[<reason>]: <message>` means the command did not run, or
did not finish. Never run the command on this machine instead. Act on the reason:

| Reason | What to do |
|---|---|
| `usage` | Read `offbox run --help` and correct the command. |
| `not_mounted` | The folder is not shared. Use `-C` with a shared folder, or work on this machine. |
| `unknown_target`, `ambiguous_target` | Choose one of the targets in the message with `-t`. |
| `program_not_found` | The program is not on the remote side, or it is built into the shell: use `-c`. |
| `connect_failed` | The remote side was not reached. In a sandbox, network access is blocked: ask to run this command with network access, then run it again. Otherwise tell the user the message. |
| `connection_lost` | The command was cut off and its remote processes were ended. Run it again once. |
| anything else | The setup is broken. Stop, tell the user the message, and offer to run `offbox doctor`. Change the setup only when the user asks. |

## Limits

- The remote command reads an empty standard input.
- When the command ends, is cancelled, or loses its connection, every process it started on the
  remote side is ended. A server cannot be left running this way.
- A path glued to an option (`-I/abs/dir`) is not converted to a remote path. Put a space before
  it or use a relative path.
