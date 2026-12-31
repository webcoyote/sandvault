//! The host user's git identity, for a sandbox home that has none.
//!
//! sandvault 1 copied the host user's global `user.name` and `user.email`
//! into the sandbox's `~/.gitconfig`, so that commits an agent makes carry
//! the user's name. sv2 does the same without writing in the sandbox home:
//! `sv2` reads its own user's configuration (a host-side read of the host
//! user's files), renders a `[user]` section here, and passes it to the
//! launcher, which as the sandbox user writes `~/.gitconfig` only when
//! there is none (see `guest/launch.sh`). A `.gitconfig` the user keeps in
//! `~/.config/sandvault2/home` takes precedence: it is copied in first.

use std::path::Path;
use std::process::{Command, Stdio};

/// The variable the launcher reads the section from.
pub const SEED_VAR: &str = "SV_SEED_GITCONFIG";

/// The git to read the host user's configuration with: Homebrew's, or
/// Apple's when the Command Line Tools are installed. Apple's `/usr/bin/git`
/// without them offers to install them, in a window, which a session start
/// should not do.
pub fn host_git(brew: Option<&str>) -> Option<String> {
    if let Some(brew) = brew {
        let git = format!("{brew}/bin/git");
        if crate::is_program(&git) {
            return Some(git);
        }
    }
    let tools = Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    (tools && Path::new("/usr/bin/git").exists()).then(|| "/usr/bin/git".to_string())
}

/// One value of the host user's global configuration, or `None` when it is
/// not set. Run from `/`, so that no repository's configuration is read.
/// git's own complaints, about a configuration it cannot parse, are shown.
fn global_value(git: &str, key: &str) -> Option<String> {
    let out = Command::new(git)
        .args(["config", "--global", "--includes", "--get", key])
        .current_dir("/")
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    Some(text.strip_suffix('\n').unwrap_or(&text).to_string())
}

/// `value` as a quoted git configuration value, or `None` when it cannot be
/// one: empty, or holding a control character (a newline would end the
/// line and start another key).
fn quoted(value: &str) -> Option<String> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return None;
    }
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    Some(format!("\"{escaped}\""))
}

/// The `[user]` section for `name` and `email`, with whichever of them can
/// be written; `None` when neither can.
pub fn section(name: Option<&str>, email: Option<&str>) -> Option<String> {
    let lines: Vec<String> = [("name", name), ("email", email)]
        .into_iter()
        .filter_map(|(key, value)| Some(format!("\t{key} = {}\n", quoted(value?)?)))
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "# Written by sandvault2 from your own git configuration, because this\n\
         # home had none. It is yours now: sandvault2 will not change it again.\n\
         [user]\n{}",
        lines.concat()
    ))
}

/// `SV_SEED_GITCONFIG=...` for the launcher, when the host user has an
/// identity to give.
pub fn seed_env(brew: Option<&str>) -> Option<String> {
    let git = host_git(brew)?;
    let name = global_value(&git, "user.name");
    let email = global_value(&git, "user.email");
    let text = section(name.as_deref(), email.as_deref())?;
    Some(format!("{SEED_VAR}={text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What git itself reads back from a file holding `text`.
    fn git_reads(text: &str, key: &str) -> Vec<String> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("sv2-identity-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("gitconfig");
        std::fs::write(&file, text).unwrap();
        let git = host_git(crate::agent::brew_prefix()).expect("git, to check what it reads");
        let out = Command::new(git)
            .args(["config", "--file"])
            .arg(&file)
            .args(["--get-regexp", key])
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    }

    #[test]
    fn values_arrive_unchanged() {
        for name in [
            "Pat Wyatt",
            "  spaced  ",
            r#"Pat "the cat" O'Brien"#,
            r"back\slash\",
            "Ünïcødé 名前",
            "semi; colon # hash [bracket]",
        ] {
            let text = section(Some(name), Some("pat@example.com")).unwrap();
            assert_eq!(
                git_reads(&text, "."),
                [
                    format!("user.name {name}"),
                    "user.email pat@example.com".to_string()
                ],
                "{text}"
            );
        }
    }

    #[test]
    fn a_value_cannot_add_other_configuration() {
        let evil = "x\n[core]\n\tsshCommand = touch /tmp/pwned";
        assert_eq!(section(Some(evil), None), None);
        let text = section(Some(evil), Some("a@b")).unwrap();
        assert_eq!(git_reads(&text, "."), ["user.email a@b"]);
        for c in ['\r', '\t', '\0', '\u{1b}'] {
            assert_eq!(quoted(&format!("a{c}b")), None, "{c:?}");
        }
    }

    #[test]
    fn nothing_to_give_is_no_section() {
        assert_eq!(section(None, None), None);
        assert_eq!(section(Some(""), Some("")), None);
        let only_email = section(None, Some("a@b")).unwrap();
        assert!(!only_email.contains("name ="), "{only_email}");
    }
}
