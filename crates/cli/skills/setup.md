# Setting up offbox

Done means: `offbox doctor -t <name>` prints only `ok` lines, and `offbox install` reports every
file as `installed` or `unchanged`.

Go through the steps in order. Run the check of a step before going on, and fix the step when
its check fails. A step marked **user** needs a person: ask the user to do it, and wait.

## Ask first

Ask the user for whatever is missing:

- the remote machine, as an ssh host name;
- the folder on the remote machine that holds the source;
- where that folder is connected on this machine, or where it should be.

## Steps

1. **offbox on this machine.** Check: `offbox --version`.
2. **The remote machine answers, and runs the same offbox.** Check: `offbox doctor --ssh <host>`
   prints one `ok` line. Otherwise act on the reason in its `FAIL[<reason>]` line:
   - `connect_failed`: the login failed (user). The user sets up an ssh key for that host. Do not
     add options that skip the host key check.
   - `no_serve` or `version_mismatch`: offbox is missing on the remote machine, is not found
     there, or is another version. Ask the user, then see `offbox skills get setup --ref install`.
     When it is installed but not on the PATH, check again with `--remote-bin <its full path>`
     and give the same option to `offbox target add` in step 5.
   - `connect_program_missing`: there is no ssh client on this machine; tell the user.
3. **The remote folder is shared (user; needs administrator rights there).** See
   `offbox skills get setup --ref sharing`.
4. **The share is connected on this machine.** Same reference. The user enters any password.
5. **Write the target into the configuration file.**
   `offbox target add <name> --ssh <host> --local <folder on this machine> --remote <the same folder on the remote machine>`.
   It keeps what is already in the file. To change a target, `offbox target remove <name>` and
   add it again.
6. **Check everything.** `offbox doctor -t <name>`. Act on each `FAIL[<reason>]` line:

   | Reason | What to do |
   |---|---|
   | `connect_failed`, `no_serve`, `version_mismatch` | Step 2. |
   | `local_root_missing` | Step 4: the share is not connected at the local folder. |
   | `remote_folder_missing` | Step 5 with the right remote folder, or step 3. |
   | `not_same_folder` | Step 5: the two folders given are not one folder. |
   | anything else | Tell the user the line. |

   A `warn[<reason>]` line still works; tell the user what it says.
7. **Install the skill and the rule.** `offbox install`. When they are installed already, every
   line says `unchanged`.

## Agents that run commands in a sandbox

offbox starts ssh, so it needs the network. See `offbox skills get setup --ref sandbox`.
