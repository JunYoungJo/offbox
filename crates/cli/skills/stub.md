---
name: offbox
description: Runs build, test and other commands on the remote machine that shares this project's folder, through the `offbox` CLI. Use when instructions or the user say commands run remotely or mention offbox, or before building or testing in a folder that `offbox where` reports as shared. Not for reading or editing files, which stay local.
---
<!-- offbox:skill -->

# offbox

This file says when `offbox` applies and what always holds while it is in use. The guide comes
from the installed program, so that it always matches the installed version.

## Rules while offbox is in use

- In a folder that `offbox where` reports as shared, build, test and run programs only with
  `offbox run`. Read and edit files here with your normal tools.
- When `offbox` fails, never run the command on this machine instead, unless the user asks for
  that. If `offbox` cannot be started, stop and tell the user what the shell reported; do not
  install offbox. If it ends with exit code 125 and `offbox: error[<reason>]`, act on the reason
  as the guide says.
- Do not pipe `offbox run` into `head`, `tail` or `grep`. The log file named on the last stderr
  line holds the complete output.

## The guide

Run this before your first `offbox` command, and again whenever its text is no longer in this
conversation:

```bash
offbox skills get use
```

Read it and follow it. For commands and flags, `offbox --help` and `offbox <command> --help` are
the reference.

## Setting offbox up

Only when the user asks to set up or repair offbox:

```bash
offbox skills get setup
```
