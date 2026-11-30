//! How the result of a command is shown: the exit code of this program and the summary line.

use std::time::Duration;

use offbox_client::run::{ExitStatus, RunReport};

/// offbox itself failed. The same code `docker run` and `env` use for their own failures.
pub(crate) const FAILURE: i32 = 125;

/// The command was cancelled from this side: 128 + SIGINT, as a shell reports Ctrl-C.
pub(crate) const CANCELLED: i32 = 130;

/// Codes that a process can report on every supported system.
const PORTABLE_CODES: std::ops::RangeInclusive<i64> = 0..=255;

/// Reported when the remote code cannot be passed on as it is.
const OUT_OF_RANGE: i32 = 1;

pub(crate) fn exit_code(report: &RunReport) -> i32 {
    if report.cancelled {
        return CANCELLED;
    }
    match report.status {
        ExitStatus::Code(code) if PORTABLE_CODES.contains(&code) => i32::try_from(code).unwrap_or(OUT_OF_RANGE),
        ExitStatus::Code(_) => OUT_OF_RANGE,
        ExitStatus::Signal(signal) => 128_i32.saturating_add(signal).clamp(129, 255),
    }
}

/// The last line written for a command that ran.
pub(crate) fn summary(report: &RunReport) -> String {
    let outcome = if report.cancelled {
        "cancelled".to_string()
    } else {
        match report.status {
            ExitStatus::Code(code) if PORTABLE_CODES.contains(&code) => format!("exit {code}"),
            ExitStatus::Code(code) => format!("exit {code:#X} (reported as {OUT_OF_RANGE})"),
            ExitStatus::Signal(signal) => match signal_name(signal) {
                Some(name) => format!("killed by signal {signal} ({name})"),
                None => format!("killed by signal {signal}"),
            },
        }
    };
    let mut line = format!("offbox: {outcome} after {}", elapsed(report.elapsed));
    if let Some(log) = &report.log {
        line.push_str(&format!("; log: {}", log.display()));
    }
    line
}

/// Names of the signals that have the same number on Linux and macOS.
fn signal_name(signal: i32) -> Option<&'static str> {
    Some(match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        6 => "SIGABRT",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        _ => return None,
    })
}

fn elapsed(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 60 { format!("{}m{:02}s", seconds / 60, seconds % 60) } else { format!("{seconds}s") }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use offbox_client::run::{ExitStatus, RunReport};

    use super::{exit_code, summary};

    fn report(status: ExitStatus) -> RunReport {
        RunReport { status, cancelled: false, elapsed: Duration::from_secs(12), log: None, warnings: Vec::new() }
    }

    #[test]
    fn codes_a_process_can_report_everywhere_are_passed_on() {
        for code in [0, 1, 9, 125, 254, 255] {
            assert_eq!(i64::from(exit_code(&report(ExitStatus::Code(code)))), code);
        }
    }

    #[test]
    fn other_codes_are_reported_as_one() {
        for code in [256, -1, 0xC000_0005, i64::MAX] {
            assert_eq!(exit_code(&report(ExitStatus::Code(code))), 1);
        }
    }

    #[test]
    fn a_signal_is_reported_the_way_a_shell_does() {
        assert_eq!(exit_code(&report(ExitStatus::Signal(9))), 137);
        assert_eq!(exit_code(&report(ExitStatus::Signal(15))), 143);
        assert_eq!(exit_code(&report(ExitStatus::Signal(1_000))), 255);
    }

    #[test]
    fn a_cancelled_command_is_reported_as_cancelled_whatever_its_status() {
        let cancelled = RunReport { cancelled: true, ..report(ExitStatus::Signal(15)) };
        assert_eq!(exit_code(&cancelled), 130);
        assert_eq!(summary(&cancelled), "offbox: cancelled after 12s");
    }

    #[test]
    fn the_summary_states_how_the_command_ended() {
        assert_eq!(summary(&report(ExitStatus::Code(0))), "offbox: exit 0 after 12s");
        assert_eq!(
            summary(&report(ExitStatus::Code(0xC000_0005))),
            "offbox: exit 0xC0000005 (reported as 1) after 12s"
        );
        assert_eq!(summary(&report(ExitStatus::Signal(9))), "offbox: killed by signal 9 (SIGKILL) after 12s");
        assert_eq!(summary(&report(ExitStatus::Signal(40))), "offbox: killed by signal 40 after 12s");
    }

    #[test]
    fn the_summary_names_the_log_and_shows_minutes() {
        let long = RunReport {
            elapsed: Duration::from_secs(125),
            log: Some(PathBuf::from("/logs/a.log")),
            ..report(ExitStatus::Code(3))
        };
        assert_eq!(summary(&long), "offbox: exit 3 after 2m05s; log: /logs/a.log");
    }
}
