use adw::prelude::*;
use base::{
    args,
    consts::SYSTEMD_ANALYZE,
    file::{SysdBaseError, commander},
};
use std::{borrow::Cow, ffi::OsStr, process::Stdio};
use tokio::io::{AsyncBufReadExt, BufReader};
use tracing::{debug, error, info, warn};

use crate::{consts::WARNING_CSS, widget::creator::unit_file::ON_CALENDAR};

#[derive(Debug, Default)]
pub struct SystemdAnalayseOutput {
    pub exit_status: i32,
    pub output: String,
    pub error: String,
}

impl SystemdAnalayseOutput {
    fn new(exit_status: i32, output: String, error: String) -> Self {
        Self {
            exit_status,
            output,
            error,
        }
    }
}

pub async fn validate_calendar(calendar: &str) -> Result<SystemdAnalayseOutput, SysdBaseError> {
    let cmd = args![SYSTEMD_ANALYZE, "calendar", calendar];
    execute_command(&cmd).await
}

pub async fn validate_timespan(timespan: &str) -> Result<SystemdAnalayseOutput, SysdBaseError> {
    let cmd = args![SYSTEMD_ANALYZE, "timespan", timespan];
    execute_command(&cmd).await
}

macro_rules! read_std {
    ($reader:expr) => {{
        let mut out = String::new();
        let mut first = true;
        while let Some(line) = $reader.next_line().await? {
            if first {
                first = false
            } else {
                out.push('\n');
            }
            out.push_str(line.trim_ascii());
        }
        out
    }};
}

pub async fn execute_command(
    prog_n_args: &[&OsStr],
) -> Result<SystemdAnalayseOutput, SysdBaseError> {
    let mut cmd = commander(prog_n_args, None);

    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error: std::io::Error| SysdBaseError::create_command_error(&cmd, error))?;

    let stdout = child
        .stdout
        .take()
        .ok_or("Child did not have a handle to stdout")?;
    //.expect("child did not have a handle to stdout");

    let stderr = child
        .stderr
        .take()
        .ok_or("Child did not have a handle to stderr")?;

    let handle: tokio::task::JoinHandle<Result<i32, SysdBaseError>> = tokio::spawn(async move {
        let exit_status = child.wait().await?;
        if exit_status.success() {
            info!("Script executed with success");
            return Ok(0);
        }

        let code = exit_status
            .code()
            .inspect(|code| warn!("Subprocess exit code: {code:?}"))
            .ok_or("Subprocess exit code: None")?;

        Ok(code)
    });

    let mut reader_out = BufReader::new(stdout).lines();
    let mut reader_err = BufReader::new(stderr).lines();
    debug!("Going to read out");

    let std_out = read_std!(reader_out);

    debug!("Going to read err");

    let std_err = read_std!(reader_err);

    debug!("Going to wait");

    match handle.await? {
        Ok(code) => Ok(SystemdAnalayseOutput::new(code, std_out, std_err)),
        Err(SysdBaseError::ErrorExit(code)) => {
            Ok(SystemdAnalayseOutput::new(code, std_out, std_err))
        }
        Err(err) => Err(err),
    }
}

pub fn validate_time(label: Cow<'_, str>, entry_row: adw::EntryRow) {
    let time_text = entry_row.text();
    let analyse_output = if time_text.is_empty() {
        SystemdAnalayseOutput::default()
    } else {
        let result = if label.starts_with(ON_CALENDAR) {
            systemd::runtime().block_on(async move { validate_calendar(time_text.as_str()).await })
        } else {
            systemd::runtime().block_on(async move { validate_timespan(time_text.as_str()).await })
        };

        match result {
            Ok(validation_output) => validation_output,
            Err(err) => {
                error!("Validation Error {err:?}");
                return;
            }
        }
    };

    if analyse_output.exit_status == 0 {
        entry_row.set_tooltip_text(Some(&format!("{}\n{}", label, analyse_output.output)));
        entry_row.set_title(&label);
        entry_row.remove_css_class(WARNING_CSS);
    } else {
        entry_row.set_title(&format!("{}\n{}", label, analyse_output.error));
        entry_row.set_tooltip_text(None);
        entry_row.add_css_class(WARNING_CSS);
    }
}

#[cfg(test)]
mod test {
    use test_base::init_logs;
    use tracing::error;

    use super::*;

    fn show_output(ts: SystemdAnalayseOutput) {
        if ts.exit_status == 0 {
            info!("\n{:?}\n", ts);
        } else {
            error!("\n{:?}\n", ts);
        }
    }

    #[tokio::test]
    async fn test_calendar1() -> Result<(), SysdBaseError> {
        init_logs();
        let ts = validate_calendar("2027-11-28 23:02:15").await?;

        show_output(ts);
        Ok(())
    }

    #[tokio::test]
    async fn test_timespan() -> Result<(), SysdBaseError> {
        init_logs();
        let ts = validate_timespan("1h").await?;

        show_output(ts);
        Ok(())
    }

    #[tokio::test]
    async fn test_timespan_fail() -> Result<(), SysdBaseError> {
        init_logs();
        let ts = validate_timespan("1 fail").await?;
        show_output(ts);
        Ok(())
    }
}
