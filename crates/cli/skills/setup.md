# Setting up offbox

Done means: `offbox doctor` prints only `ok` lines for the target, and the skill is installed.

Go through the steps in order. Run the check of a step before going on, and fix the step when
its check fails. A step marked **user** needs a person: ask the user to do it, and wait.

## Ask first

Ask the user for whatever is missing:

- the remote machine, as an ssh host name;
- the folder on the remote machine that holds the source;
- where that folder is connected on this machine, or where it should be.

## Steps

1. **offbox on this machine.** Check: `offbox --version`.
2. **Login without a password (user).** Check: `ssh -o BatchMode=yes <host> exit` ends with
   code 0. If not, the user sets up an ssh key for that host. Do not add options that skip the
   host key check.
3. **offbox on the remote machine.** Check: `ssh -o BatchMode=yes <host> offbox --version` prints
   the version from step 1. If it is missing, ask the user, then see
   `offbox skills get setup --ref install`.
4. **The remote folder is shared (user; needs administrator rights there).** See
   `offbox skills get setup --ref sharing`.
5. **The share is connected on this machine.** Same reference. The user enters any password.
6. **Write the target into the configuration file.** `offbox --help` names the file. One target:

   ```toml
   [targets.<name>]
   ssh = "<host>"

   [[targets.<name>.mounts]]
   local = '<folder on this machine>'
   remote = '<the same folder on the remote machine>'
   ```

   Keep what is already in the file.
7. **Check everything.** `offbox doctor -t <name>`. Every line must start with `ok`. A `FAIL`
   line says what is wrong; go back to the step it belongs to.
8. **Install the skill.** `offbox skills install`.

## Agents that run commands in a sandbox

offbox starts ssh, so it needs the network. See `offbox skills get setup --ref sandbox`.
