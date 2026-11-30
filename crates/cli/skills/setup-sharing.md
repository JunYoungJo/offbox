# Sharing the folder

offbox does not move files. Both machines must see one folder: the machine that holds the files
shares it, the other one connects to it. Which machine holds the files is the user's choice;
usually it is the remote machine, because builds are slow on a folder that comes over the network.

Exact commands are not listed here: they differ between system versions. Use the system's own
tools and help, show the user each command that needs administrator rights before it is run, and
never put a password on a command line.

| System | Sharing a folder | Connecting to a share |
|---|---|---|
| Windows | Built in (SMB file sharing). Needs an administrator. | Built in (map a network drive). No administrator needed. |
| macOS | Built in (File Sharing, SMB). Needs an administrator. | Built in (connect to an SMB server). No administrator needed. |
| Linux | Not built in. A package such as Samba must be installed and configured, as root. | Needs root and, on most systems, a package for mounting SMB shares. |

Where only ssh is open between the machines, the folder can be connected over ssh (sshfs)
instead. Linux has it as a package; Windows and macOS need extra software for it.

## What to write down for the configuration

- The folder as this machine sees it, for example `Z:\` or `/Volumes/src`.
- The same folder as the remote machine sees it, for example `D:\src` or `/srv/src`.

## Check

`offbox doctor` creates a small file through one side and looks for it through the other. It
reports `are the same folder` when the two paths really are one folder.
