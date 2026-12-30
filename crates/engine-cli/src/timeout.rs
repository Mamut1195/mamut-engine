//! Isolated SDK parser extension and native cooperative timer.
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use mamut_workflow_cli::FailureKind;

use crate::Control;

pub(crate) fn parse_global_args(
    args: &[String],
) -> Result<(Vec<String>, Option<f64>, engine_api::Lang), FailureKind> {
    let mut forwarded = Vec::with_capacity(args.len());
    let mut timeout = None;
    let mut lang = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--timeout" {
            if timeout.is_some() {
                return Err(FailureKind::Usage);
            }
            timeout = Some(parse_seconds(args.next().ok_or(FailureKind::Usage)?)?);
        } else if arg == "--lang" {
            if lang.is_some() {
                return Err(FailureKind::Usage);
            }
            lang = Some(
                engine_api::Lang::parse(args.next().ok_or(FailureKind::Usage)?)
                    .map_err(|_| FailureKind::Usage)?,
            );
        } else if arg.starts_with("--lang=") {
            return Err(FailureKind::Usage);
        } else {
            forwarded.push(arg.clone());
            // The base consumes the next token of these flags as a value,
            // even if it later rejects it. Do not reinterpret it as timeout.
            if matches!(
                arg.as_str(),
                "--catalog" | "--workflow" | "--progress" | "--input" | "--selection"
            ) {
                if let Some(value) = args.next() {
                    forwarded.push(value.clone());
                }
            }
        }
    }
    // The flag takes precedence even over an invalid or non-Unicode variable.
    if timeout.is_none() {
        if let Some(value) = std::env::var_os("MAMUT_ENGINE_TIMEOUT") {
            timeout = Some(parse_seconds(value.to_str().ok_or(FailureKind::Usage)?)?);
        }
    }
    Ok((forwarded, timeout, lang.unwrap_or_default()))
}

fn parse_seconds(value: &str) -> Result<f64, FailureKind> {
    let seconds: f64 = value.parse().map_err(|_| FailureKind::Usage)?;
    if !seconds.is_finite() || seconds <= 0.0 || seconds > 31_536_000.0 {
        return Err(FailureKind::Usage);
    }
    Ok(seconds)
}

// The deadline only classifies an observed cancellation. A terminal result
// already obtained retains its semantics even if the clock expires before the check.
pub(crate) fn resolve<T>(result: Result<T, FailureKind>, expired: bool) -> Result<T, FailureKind> {
    result.map_err(|kind| {
        if expired && kind == FailureKind::Cancelled {
            FailureKind::Timeout
        } else {
            kind
        }
    })
}

pub(crate) struct Timer {
    stop: Sender<()>,
    thread: Option<JoinHandle<()>>,
    expired: Arc<AtomicBool>,
}

impl Timer {
    pub(crate) fn start(seconds: f64, control: Control) -> Result<Self, FailureKind> {
        let started = Instant::now();
        let deadline = Duration::try_from_secs_f64(seconds)
            .ok()
            .and_then(|duration| started.checked_add(duration));
        let (stop, receiver) = mpsc::channel();
        control.sync();
        let token = control.token();
        let cancel_file = control.cancel_file;
        let expired = Arc::new(AtomicBool::new(false));
        let thread_expired = Arc::clone(&expired);
        let thread = thread::Builder::new()
            .name("mamut-engine-timeout".into())
            .spawn(move || {
                loop {
                    // If the platform cannot represent the deadline as an Instant,
                    // wait in chunks within the validated time limit.
                    let wait = match deadline {
                        Some(deadline) => deadline.saturating_duration_since(Instant::now()),
                        None => match Duration::try_from_secs_f64(
                            (seconds - started.elapsed().as_secs_f64()).clamp(0.0, 86400.0),
                        ) {
                            Ok(wait) => wait,
                            Err(_) => return,
                        },
                    };
                    if !matches!(receiver.recv_timeout(wait), Err(RecvTimeoutError::Timeout)) {
                        return;
                    }
                    if deadline.is_none() && started.elapsed().as_secs_f64() < seconds {
                        continue;
                    }
                    if !token.is_cancelled()
                        && !cancel_file.as_ref().is_some_and(|path| path.exists())
                    {
                        thread_expired.store(true, Ordering::Release);
                        token.cancel();
                    }
                    return;
                }
            })
            .map_err(|_| FailureKind::Internal)?;
        // A deadline already in the past must stop the run before it starts,
        // however long the system takes to schedule the thread.
        let mut thread = Some(thread);
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            if let Some(thread) = thread.take() {
                let _ = thread.join();
            }
        }
        Ok(Self {
            stop,
            thread,
            expired,
        })
    }

    pub(crate) fn expired(&self) -> bool {
        self.expired.load(Ordering::Acquire)
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // Wake and join the thread even when finishing long before the deadline.
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_token_in_base_flag_value_is_forwarded() {
        for flag in ["--catalog", "--workflow", "--progress", "--input"] {
            let args = ["run", flag, "--timeout", "5", "--timeout", "60"].map(String::from);
            let (forwarded, timeout, lang) = parse_global_args(&args).unwrap();
            assert_eq!(forwarded, ["run", flag, "--timeout", "5"]);
            assert_eq!(timeout, Some(60.0));
            assert_eq!(lang, engine_api::Lang::En);
        }
    }

    #[test]
    fn language_tokens_in_sdk_flag_values_are_never_reinterpreted() {
        for flag in ["--catalog", "--workflow", "--progress", "--input"] {
            let args = ["run", flag, "--lang", "--lang", "pt", "--timeout", "60"].map(String::from);
            let (forwarded, timeout, lang) = parse_global_args(&args).unwrap();
            assert_eq!(forwarded, ["run", flag, "--lang"]);
            assert_eq!(timeout, Some(60.0));
            assert_eq!(lang, engine_api::Lang::Pt);
        }
    }

    #[test]
    fn terminal_result_survives_deadline_before_post_dispatch_check() {
        // Expiration already visible when checking a completed dispatch, without sleeps.
        assert_eq!(resolve(Ok(42), true), Ok(42));
        for kind in [
            FailureKind::Usage,
            FailureKind::Document,
            FailureKind::Validation,
            FailureKind::Unsupported,
            FailureKind::NotConverged,
            FailureKind::Method,
            FailureKind::Internal,
        ] {
            assert_eq!(resolve::<()>(Err(kind), true), Err(kind));
        }
        assert_eq!(
            resolve::<()>(Err(FailureKind::Cancelled), true),
            Err(FailureKind::Timeout)
        );
        assert_eq!(
            resolve::<()>(Err(FailureKind::Cancelled), false),
            Err(FailureKind::Cancelled)
        );
    }
}
