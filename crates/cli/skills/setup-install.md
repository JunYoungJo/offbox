# Installing offbox on the remote machine

The remote machine needs the same version of offbox as this machine. `offbox --version` shows it.

- Install it the way it was installed here, on the remote machine.
- The program must be found in a session that is not interactive. Check with
  `offbox doctor --ssh <host>`. If the program is installed but not found, check with
  `offbox doctor --ssh <host> --remote-bin <its full path>`, and give the same option to
  `offbox target add`.
- Ask the user before installing anything on the remote machine.
