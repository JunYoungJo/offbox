---
name: offbox
description: Runs build, test and other commands on the remote machine that shares this project's folder, through the `offbox` CLI. Use when project instructions or the user say commands run remotely or mention offbox, or before building or testing in a folder that `offbox where` reports as shared. Not for reading or editing files, which stay local.
---
<!-- offbox:skill -->

# offbox

This file only says when `offbox` applies. The guide comes from the installed program, so that it
always matches the installed version.

## Before the first `offbox` command in a session

```bash
offbox skills get use
```

Read it and follow it. For commands and flags, `offbox --help` and `offbox <command> --help` are
the reference.

## If `offbox` cannot be run

Stop and tell the user what the shell reported. Do not install offbox, and do not build or test on
this machine instead, unless the user asks for that.

## Setting offbox up

Only when the user asks to set up or repair offbox:

```bash
offbox skills get setup
```
