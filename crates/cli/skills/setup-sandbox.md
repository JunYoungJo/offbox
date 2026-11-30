# Agents that run commands in a sandbox

Some agents run commands in a sandbox that blocks the network and limits where files can be
written. Codex does this by default.

## The network

`offbox run` starts the target's connect command, usually ssh. When the sandbox blocks the
network, ssh prints `Operation not permitted` and offbox ends with
`offbox: error[connect_failed]`.

- For one command: ask to run it with network access.
- For good: the user allows network access for the workspace in the agent's own settings. This
  is the user's decision; do not change those settings yourself.

## The log file

offbox keeps its logs in the user's log folder. When that folder cannot be written, the log goes
to the temporary folder instead. The last line on stderr always names the file that was written.
