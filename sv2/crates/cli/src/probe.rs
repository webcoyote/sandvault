//! Ask a sandbox profile whether it allows an operation, without doing it
//! (TASK-0119, TASK-0120, TASK-0122).
//!
//! `sv2` starts `/bin/cat` under `sandbox-exec -f PROFILE` and asks the
//! kernel about that process with `sandbox_check`, from outside it. The
//! spike TASK-0119 measured, on macOS 27.2, that the answer is the real
//! operation's (for the same profile, the same user), checked from inside
//! the sandboxed process or from outside it alike, for:
//!
//! - `mach-lookup` of a global name, always;
//! - `file-read-data`, `file-write-data` and `network-outbound` to a unix
//!   socket, of a path, only when the path exists and the process asking
//!   can reach it (every directory on the way searchable). Of any other
//!   path the answer is "refused" whatever the profile says.
//!
//! TASK-0122 measured, the same way:
//!
//! - `file-read-metadata` of a path that exists, asked with
//!   `SANDBOX_CHECK_NOFOLLOW` (`Filter::Link`). The log names the object
//!   refused, a symbolic link itself when the rule refused the link; asked
//!   from outside without the flag, the check follows the link and answers
//!   for its target only.
//! - `file-write-create` of a path that exists, whose answer is that of a
//!   real create once it is removed. Of a new path the answer is
//!   "refused", and asking of its directory instead disagrees with a rule
//!   on the file's name.
//!
//! `SANDBOX_CHECK_NO_REPORT` keeps a check out of the system log. No
//! `CANONICAL` flag: with it a path through a symbolic link is refused.
//! `NOFOLLOW` leaves the last part of the path alone, not the directories
//! on the way.
//!
//! So nothing is built or run to ask but `sv2` itself, built from this
//! source and installed by the host user, and a system binary: no probe a
//! sandbox user could have built or replaced. The profile is a file of the
//! caller's in a host-only directory.
//!
//! `sandbox_check` is not a documented API. Its prototype and filter
//! numbers are WebKit's (SandboxSPI.h); the flags are the constants
//! libsystem_sandbox exports.

use std::ffi::{c_char, c_int, CString};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sv2_common::{Error, Obelus};

extern "C" {
    fn sandbox_check(pid: libc::pid_t, operation: *const c_char, filter: c_int, ...) -> c_int;
    static SANDBOX_CHECK_NO_REPORT: c_int;
    static SANDBOX_CHECK_NOFOLLOW: c_int;
}

/// What an argument of a check is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// A path, as `(literal ...)`, `(subpath ...)` and the like match it.
    Path,
    /// A path whose last part, if a symbolic link, is asked about itself,
    /// not the file it points to.
    Link,
    /// A Mach service, as `(global-name ...)` matches it.
    GlobalName,
}

impl Filter {
    fn number(self) -> c_int {
        match self {
            Filter::Path => 1,
            // SAFETY: a constant of libsystem_sandbox.
            Filter::Link => 1 | unsafe { SANDBOX_CHECK_NOFOLLOW },
            Filter::GlobalName => 2,
        }
    }
}

/// The program the profile is loaded for: in every Mac's sealed system
/// volume, and it waits on its standard input, which `Probe` holds, so it
/// ends when `sv2` does, however `sv2` ends.
const SANDBOXED: &str = "/bin/cat";

/// `sandbox-exec` loads a profile in well under a second.
const START_LIMIT: Duration = Duration::from_secs(10);

/// Whether process `pid` is in a sandbox.
fn sandboxed(pid: libc::pid_t) -> bool {
    // SAFETY: a null operation asks only whether the process is sandboxed;
    // no argument follows.
    unsafe { sandbox_check(pid, std::ptr::null(), 0) == 1 }
}

/// A process under a profile, to ask about.
pub struct Probe {
    child: Child,
    pid: libc::pid_t,
}

impl Probe {
    /// Start `SANDBOXED` under the profile at `profile`, with `params`
    /// before `-f` (`-D NAME=VALUE`, as the helper gives them), as this
    /// user, and wait until the kernel has it in the sandbox. `what` names
    /// the profile in an error.
    pub fn start(profile: &Path, params: &[String], what: &str) -> Result<Probe, Error> {
        let child = Command::new("/usr/bin/sandbox-exec")
            .args(params)
            .arg("-f")
            .arg(profile)
            .arg(SANDBOXED)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                Error::new(
                    format!("cannot run sandbox-exec: {e}"),
                    Obelus("skittish ferret"),
                )
            })?;
        let pid = libc::pid_t::try_from(child.id()).map_err(|_| {
            Error::new(
                "sandbox-exec has a process ID that does not fit",
                Obelus("oversized ferret"),
            )
        })?;
        let mut probe = Probe { child, pid };
        let start = Instant::now();
        loop {
            if let Some(err) = probe.ended() {
                return Err(Error::new(
                    format!("sandbox-exec does not run {SANDBOXED} under {what}: {err}"),
                    Obelus("reluctant marionette"),
                ));
            }
            if sandboxed(probe.pid) {
                return Ok(probe);
            }
            if start.elapsed() > START_LIMIT {
                return Err(Error::new(
                    format!(
                        "sandbox-exec did not load {what} within {} seconds",
                        START_LIMIT.as_secs()
                    ),
                    Obelus("drowsy marionette"),
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// What `sandbox-exec` said when it ended, or None while it runs.
    fn ended(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => {
                let mut err = String::new();
                if let Some(mut e) = self.child.stderr.take() {
                    let _ = e.read_to_string(&mut err);
                }
                let err = err.trim();
                Some(if err.is_empty() {
                    status.to_string()
                } else {
                    err.to_string()
                })
            }
            Err(e) => Some(e.to_string()),
        }
    }

    /// Whether the profile allows `operation` of `arg`.
    pub fn allows(&self, operation: &str, filter: Filter, arg: &str) -> Result<bool, Error> {
        let (Ok(op), Ok(a)) = (CString::new(operation), CString::new(arg)) else {
            return Err(Error::new(
                "cannot ask the sandbox about a name with a NUL in it",
                Obelus("nullified oracle"),
            ));
        };
        // SAFETY: both pointers are to NUL-terminated strings that live
        // until the call returns; a filter of a path or a name takes one
        // string. SANDBOX_CHECK_NO_REPORT is a constant of libsystem_sandbox.
        let r = unsafe {
            sandbox_check(
                self.pid,
                op.as_ptr(),
                filter.number() | SANDBOX_CHECK_NO_REPORT,
                a.as_ptr(),
            )
        };
        match r {
            0 => Ok(true),
            1 => Ok(false),
            _ => Err(Error::new(
                format!(
                    "the sandbox did not answer about {operation}: {}",
                    std::io::Error::last_os_error()
                ),
                Obelus("silent oracle"),
            )),
        }
    }

    /// Make sure the answers were the profile's: the process is still
    /// there, under it, so its process ID was not another's.
    pub fn finish(mut self) -> Result<(), Error> {
        if let Some(err) = self.ended() {
            return Err(Error::new(
                format!("{SANDBOXED} under the profile ended before sv2 was done asking: {err}"),
                Obelus("impatient marionette"),
            ));
        }
        Ok(())
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A profile of the spike's kind: allow by default, one deny of each
    /// operation replay asks about.
    #[test]
    fn answers_as_the_profile_says() {
        let dir = std::env::temp_dir().join(format!("sv2-probe-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let (ok, no) = (dir.join("ok"), dir.join("no"));
        std::fs::write(&ok, "x").unwrap();
        std::fs::write(&no, "x").unwrap();
        // A symbolic link refused itself, to a file that is not.
        let link = dir.join("link");
        std::os::unix::fs::symlink(&ok, &link).unwrap();
        let profile = dir.join("p.sb");
        std::fs::write(
            &profile,
            format!(
                "(version 1)\n(allow default)\n(deny file-read-data (literal \"{}\"))\n(deny mach-lookup (global-name \"com.apple.cfprefsd.daemon\"))\n(deny file-read-data (literal (param \"NO\")))\n(deny file-read-metadata (literal \"{}\"))\n(deny file-write-create (literal \"{}\"))\n",
                no.display(),
                link.display(),
                no.display()
            ),
        )
        .unwrap();
        let params = [
            "-D".to_string(),
            format!("NO={}", dir.join("p.sb").display()),
        ];
        // This process is in none: the wait for the probe's means something.
        assert!(!sandboxed(
            libc::pid_t::try_from(std::process::id()).unwrap()
        ));
        let p = Probe::start(&profile, &params, "the test profile").unwrap();
        assert!(sandboxed(p.pid));
        let path = |p: &Path| p.display().to_string();
        assert!(p
            .allows("file-read-data", Filter::Path, &path(&ok))
            .unwrap());
        assert!(!p
            .allows("file-read-data", Filter::Path, &path(&no))
            .unwrap());
        assert!(!p
            .allows("file-read-data", Filter::Path, &path(&profile))
            .unwrap());
        assert!(p
            .allows(
                "mach-lookup",
                Filter::GlobalName,
                "com.apple.cfprefsd.agent"
            )
            .unwrap());
        assert!(!p
            .allows(
                "mach-lookup",
                Filter::GlobalName,
                "com.apple.cfprefsd.daemon"
            )
            .unwrap());
        // The link is asked about itself only with Filter::Link; with
        // Filter::Path the check follows it to the file it points to.
        assert!(!p
            .allows("file-read-metadata", Filter::Link, &path(&link))
            .unwrap());
        assert!(p
            .allows("file-read-metadata", Filter::Path, &path(&link))
            .unwrap());
        assert!(p
            .allows("file-read-metadata", Filter::Link, &path(&ok))
            .unwrap());
        // Creating a file that exists is asked as if it did not.
        assert!(p
            .allows("file-write-create", Filter::Path, &path(&ok))
            .unwrap());
        assert!(!p
            .allows("file-write-create", Filter::Path, &path(&no))
            .unwrap());
        p.finish().unwrap();
        // A profile that does not load says why.
        std::fs::write(&profile, "(version 1)\n(allow nonsense)\n").unwrap();
        let e = Probe::start(&profile, &[], "the bad profile")
            .err()
            .unwrap();
        assert!(
            e.message()
                .starts_with("sandbox-exec does not run /bin/cat under the bad profile"),
            "{}",
            e.message()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
