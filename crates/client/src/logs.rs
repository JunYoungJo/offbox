//! Log files: one per command, holding its complete output.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SECONDS_PER_DAY: u64 = 86_400;

/// Where log files are kept: `OFFBOX_LOG_DIR` if set, otherwise the place the operating
/// system (`os` is `std::env::consts::OS`) expects per-user logs. `env` looks up an
/// environment variable.
pub fn log_dir(env: impl Fn(&str) -> Option<String>, os: &str) -> Option<PathBuf> {
    let env = |name: &str| env(name).filter(|value| !value.is_empty());
    if let Some(dir) = env("OFFBOX_LOG_DIR") {
        return Some(PathBuf::from(dir));
    }
    match os {
        "windows" => Some(PathBuf::from(env("LOCALAPPDATA")?).join("offbox").join("logs")),
        "macos" => Some(PathBuf::from(env("HOME")?).join("Library").join("Logs").join("offbox")),
        _ => {
            let state = match env("XDG_STATE_HOME") {
                Some(state) => PathBuf::from(state),
                None => PathBuf::from(env("HOME")?).join(".local").join("state"),
            };
            Some(state.join("offbox").join("logs"))
        }
    }
}

/// Where logs go when the usual folder cannot be written: the system's temporary folder. An
/// agent's sandbox usually allows writing there even when it blocks the user's log folder.
pub fn fallback_dir() -> PathBuf {
    std::env::temp_dir().join("offbox").join("logs")
}

/// `YYYYMMDD-HHMMSS-<pid>.log` in UTC. Names sort in the order the files were made.
pub fn file_name(time: SystemTime, pid: u32) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let (year, month, day) = date_of_day(seconds / SECONDS_PER_DAY);
    let in_day = seconds % SECONDS_PER_DAY;
    let (hour, minute, second) = (in_day / 3600, in_day % 3600 / 60, in_day % 60);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}-{pid}.log")
}

/// Creates the log file for a command started now by this process.
pub fn create(dir: &Path) -> io::Result<(File, PathBuf)> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file_name(SystemTime::now(), std::process::id()));
    Ok((File::create(&path)?, path))
}

/// Removes the oldest log files so that at most `keep` remain.
///
/// Failures are ignored: a log that cannot be removed now is tried again after the next
/// command.
pub fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut logs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "log"))
        .collect();
    logs.sort();
    let excess = logs.len().saturating_sub(keep);
    for old in logs.into_iter().take(excess) {
        let _ = std::fs::remove_file(old);
    }
}

/// The calendar date (proleptic Gregorian, UTC) of a day counted from 1970-01-01.
///
/// This is the `civil_from_days` algorithm by Howard Hinnant: it counts in 400-year eras that
/// start on March 1st, which puts the leap day at the end of each year of the era.
fn date_of_day(days_since_epoch: u64) -> (u64, u64, u64) {
    let shifted = days_since_epoch + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 { month_from_march + 3 } else { month_from_march - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}
