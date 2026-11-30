# Installing offbox on the remote machine

The remote machine needs the same version of offbox as this machine. `offbox --version` shows it.

- Install it the way it was installed here, on the remote machine.
- The program must be found in a session that is not interactive. Check with
  `ssh -o BatchMode=yes <host> offbox --version`. If the program is installed but not found, give
  its full path in the configuration file as `remote_bin` of the target.
- Ask the user before installing anything on the remote machine.
