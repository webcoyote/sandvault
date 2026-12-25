//! The operations of the macOS sandbox: every name a denial in the log can
//! give (`Sandbox: PROCESS(PID) deny(N) OPERATION TARGET`).
//!
//! The process name comes before the operation and is the session's to
//! choose, so parse.rs takes as the operation only a word on this list:
//! a name such as `a(1) deny(1) x ` cannot then move the fields.
//!
//! The list is libsandbox's table of operations (`sb_operation_get_name`),
//! read from macOS 27.3 (26C91): the strings from `default` to
//! `xpc-message-send` in the dyld shared cache. Each but the message
//! filters and `storage-class-map` compiles in `(allow OPERATION)` under
//! `sandbox-exec`; those seven are rejected there as "not applicable in
//! this context", and are kept, since they are operations all the same. A
//! name macOS adds later is not understood until it is added here, which
//! sv2 audit says ("N lines of the log not understood"), rather than
//! guessed at. The wildcard names (`file-read*`) are rules' and not
//! reported, but harmless.

/// Every operation of the macOS sandbox, sorted.
pub const OPERATIONS: &[&str] = &[
    "appleevent-send",
    "asr-parser-enter",
    "authorization-right-obtain",
    "boot-arg-set",
    "coalition-info",
    "consume-extension",
    "darwin-notification-post",
    "default",
    "default-message-filter",
    "device*",
    "device-camera",
    "device-microphone",
    "distributed-notification-post",
    "dynamic-code-generation",
    "exception-entitlement",
    "file*",
    "file-chroot",
    "file-clone",
    "file-graft",
    "file-ioctl",
    "file-issue-extension",
    "file-link",
    "file-lock",
    "file-map-executable",
    "file-mknod",
    "file-mount",
    "file-mount-update",
    "file-read*",
    "file-read-data",
    "file-read-metadata",
    "file-read-xattr",
    "file-revoke",
    "file-search",
    "file-test-existence",
    "file-ungraft",
    "file-unmount",
    "file-write*",
    "file-write-acl",
    "file-write-create",
    "file-write-data",
    "file-write-finderinfo",
    "file-write-flags",
    "file-write-mode",
    "file-write-owner",
    "file-write-setugid",
    "file-write-times",
    "file-write-unlink",
    "file-write-xattr",
    "fs-info",
    "fs-quota*",
    "fs-quota-get",
    "fs-quota-off",
    "fs-quota-on",
    "fs-quota-set*",
    "fs-quota-set-limits",
    "fs-quota-set-usage",
    "fs-quota-stat",
    "fs-quota-sync",
    "fs-rename",
    "fs-snapshot*",
    "fs-snapshot-create",
    "fs-snapshot-delete",
    "fs-snapshot-mount",
    "fs-snapshot-revert",
    "generic-issue-extension",
    "hid-control",
    "iokit*",
    "iokit-async-external-method",
    "iokit-external-method",
    "iokit-external-trap",
    "iokit-get-properties",
    "iokit-issue-extension",
    "iokit-open*",
    "iokit-open-service",
    "iokit-open-user-client",
    "iokit-set-properties",
    "ipc*",
    "ipc-posix*",
    "ipc-posix-sem*",
    "ipc-posix-sem-create",
    "ipc-posix-sem-open",
    "ipc-posix-sem-post",
    "ipc-posix-sem-unlink",
    "ipc-posix-sem-wait",
    "ipc-posix-shm*",
    "ipc-posix-shm-read-data",
    "ipc-posix-shm-write*",
    "ipc-posix-shm-write-create",
    "ipc-posix-shm-write-data",
    "ipc-posix-shm-write-unlink",
    "ipc-sysv*",
    "ipc-sysv-msg",
    "ipc-sysv-sem",
    "ipc-sysv-shm",
    "isp-command-send",
    "job-creation",
    "lsopen",
    "mach*",
    "mach-bootstrap",
    "mach-cross-domain-lookup",
    "mach-derive-port",
    "mach-host*",
    "mach-host-exception-port-set",
    "mach-host-special-port-set",
    "mach-issue-extension",
    "mach-lookup",
    "mach-message-send",
    "mach-priv*",
    "mach-priv-host-port",
    "mach-priv-task-port",
    "mach-register",
    "mach-task*",
    "mach-task-exception-port-set",
    "mach-task-inspect",
    "mach-task-name",
    "mach-task-read",
    "mach-task-special-port*",
    "mach-task-special-port-get",
    "mach-task-special-port-set",
    "managed-preference-read",
    "necp-client-open",
    "network*",
    "network-bind",
    "network-inbound",
    "network-outbound",
    "nvram*",
    "nvram-delete",
    "nvram-get",
    "nvram-set",
    "opendirectory-user-modify",
    "process*",
    "process-codesigning",
    "process-exec*",
    "process-exec-interpreter",
    "process-exec-update-label",
    "process-fork",
    "process-info*",
    "process-info-codesignature",
    "process-info-dirtycontrol",
    "process-info-ledger",
    "process-info-listpids",
    "process-info-pidfdinfo",
    "process-info-pidfileportinfo",
    "process-info-pidinfo",
    "process-info-rusage",
    "process-info-sandbox-container",
    "process-info-setcontrol",
    "process-iopolicy*",
    "process-iopolicy-get",
    "process-iopolicy-set",
    "process-legacy-codesigning*",
    "process-legacy-codesigning-blob-get",
    "process-legacy-codesigning-cdhash-get",
    "process-legacy-codesigning-entitlements-blob-get",
    "process-legacy-codesigning-entitlements-der-blob-get",
    "process-legacy-codesigning-identity-get",
    "process-legacy-codesigning-status*",
    "process-legacy-codesigning-status-get",
    "process-legacy-codesigning-status-set",
    "process-legacy-codesigning-teamid-get",
    "process-legacy-codesigning-text-offset-get",
    "pseudo-tty",
    "qtn-exec",
    "qtn-exec-no-quarantine",
    "qtn-user",
    "sandbox-check",
    "signal",
    "socket-ioctl",
    "socket-option*",
    "socket-option-get",
    "socket-option-set",
    "storage-class-map",
    "syscall*",
    "syscall-mach",
    "syscall-mig",
    "syscall-unix",
    "sysctl*",
    "sysctl-read",
    "sysctl-write",
    "system*",
    "system-acct",
    "system-audit",
    "system-automount",
    "system-debug",
    "system-fcntl",
    "system-fsctl",
    "system-info",
    "system-kas-info",
    "system-kext*",
    "system-kext-load",
    "system-kext-query",
    "system-kext-unload",
    "system-mac*",
    "system-mac-label",
    "system-mac-syscall",
    "system-memorystatus-control",
    "system-necp-client-action",
    "system-nfssvc",
    "system-package-check",
    "system-privilege",
    "system-reboot",
    "system-sched",
    "system-set-time",
    "system-socket",
    "system-suspend-resume",
    "system-swap",
    "user-preference*",
    "user-preference-read",
    "user-preference-write",
    "xpc-message-send",
];

/// Whether `op` is an operation of the macOS sandbox.
pub fn known(op: &str) -> bool {
    OPERATIONS.binary_search(&op).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sorted_and_has_each_once() {
        assert!(OPERATIONS.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(OPERATIONS.len(), 210);
        for op in [
            "file-read-data",
            "file-read-metadata",
            "file-write-create",
            "mach-lookup",
            "network-outbound",
            "process-info-pidinfo",
            "iokit-open-user-client",
            "sysctl-read",
            "xpc-message-send",
        ] {
            assert!(known(op), "{op}");
        }
        for op in [
            "",
            "x",
            "file-read",
            "deny",
            "file-read-data ",
            "File-read-data",
        ] {
            assert!(!known(op), "{op:?}");
        }
    }

    /// Every one compiles, as sandbox-exec reads a profile: a name not
    /// there would be an unbound variable. Those that are message filters
    /// or storage classes compile only in their own place. Only on the
    /// macOS the list was read from or later: an earlier one lacks some,
    /// such as `asr-parser-enter`, which macOS 26 does not have.
    #[test]
    fn sandbox_exec_knows_each() {
        let run = |profile: &str| {
            std::process::Command::new("/usr/bin/sandbox-exec")
                .args(["-p", profile, "/usr/bin/true"])
                .output()
        };
        // Not where sandbox-exec cannot run, such as in a sandbox.
        if !run("(version 1)(allow default)").is_ok_and(|o| o.status.success()) {
            return;
        }
        let major = std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .and_then(|o| {
                let v = String::from_utf8_lossy(&o.stdout).into_owned();
                v.trim().split('.').next()?.parse::<u32>().ok()
            });
        if major.is_none_or(|m| m < 27) {
            return;
        }
        let elsewhere = [
            "default-message-filter",
            "iokit-async-external-method",
            "iokit-external-method",
            "iokit-external-trap",
            "mach-message-send",
            "storage-class-map",
            "xpc-message-send",
        ];
        let ops: Vec<&str> = OPERATIONS
            .iter()
            .copied()
            .filter(|o| !elsewhere.contains(o))
            .collect();
        let rules: String = ops.iter().map(|o| format!("(allow {o})")).collect();
        let profile = format!("(version 1)(allow default){rules}");
        let out = run(&profile).unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        // And it does refuse a name that is none.
        let out = run("(version 1)(allow default)(allow file-read-nonesuch)").unwrap();
        assert!(!out.status.success());
    }
}
