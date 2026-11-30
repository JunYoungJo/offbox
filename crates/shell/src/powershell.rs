//! Windows PowerShell and PowerShell 7.

use base64::Engine;

use crate::{Invocation, ShellError};

/// A Windows command line holds at most 32,767 characters. Leave room for the program path
/// and the other arguments.
const ENCODED_LIMIT: usize = 30_000;

/// Words do not go through PowerShell at all.
///
/// Windows PowerShell rebuilds the command line of an external program itself and drops
/// double quotes and empty arguments while doing so. Starting the program directly is the
/// only way to pass every argument unchanged, so the remote side looks the program up on
/// `PATH` and starts it.
pub(crate) fn words(words: &[String]) -> Invocation {
    Invocation { program: words[0].clone(), args: words[1..].to_vec() }
}

pub(crate) fn script(program: &str, text: &str) -> Result<Invocation, ShellError> {
    // - Progress bars are written as objects that arrive as noise in captured output.
    // - Output is switched to UTF-8; a session without a console refuses that, hence the try.
    // - PowerShell reports 0 or 1 unless told otherwise, so the script ends by passing on the
    //   exit code of the last external program.
    let wrapped = format!(
        "$ProgressPreference = 'SilentlyContinue'\n\
         try {{ [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false }} catch {{ }}\n\
         {text}\n\
         $offboxSucceeded = $?; $offboxCode = $LASTEXITCODE\n\
         if ($offboxSucceeded) {{ exit 0 }} elseif ($offboxCode) {{ exit $offboxCode }} else {{ exit 1 }}\n"
    );
    // -EncodedCommand takes base64 of UTF-16LE: plain ASCII, so no quoting rule of any layer
    // between here and PowerShell can change the script.
    let utf16: Vec<u8> = wrapped.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    if encoded.len() > ENCODED_LIMIT {
        return Err(ShellError::TooLong { shell: program.to_string(), actual: encoded.len(), limit: ENCODED_LIMIT });
    }
    let args = ["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded];
    Ok(Invocation { program: program.to_string(), args: args.iter().map(|arg| (*arg).to_string()).collect() })
}
