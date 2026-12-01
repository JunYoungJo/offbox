<!-- offbox:rule:start -->
## Remote builds (offbox)

- Before the first build, test or program run in a folder during a session, run `offbox where`
  there. Exit code 0: the folder is shared with a remote machine; use the offbox skill and run
  those commands only through `offbox run`, never on this machine. Exit code 1: work on this
  machine.
<!-- offbox:rule:end -->
