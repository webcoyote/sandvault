//! `sv2 policy check NAME --replay FILE`: which of the denials a session
//! was refused (FILE, from `sv2 audit --session ID --save FILE`) the
//! policy NAME, as it is now, would allow (TASK-0120, TASK-0122).
//!
//! NAME is rendered as the helper would render it for the session's
//! profile, loaded under `sandbox-exec` as the host user, and the sandbox
//! is asked about each denial without doing it (crate::probe). Nothing
//! needs a session or sudo, and nothing in FILE is run, opened or written:
//! it is read strictly (audit/denials.rs), and its targets are only given
//! to `sandbox_check` and looked up with stat(2) to see whether the host
//! can reach them.
//!
//! Some denials cannot be answered (TASK-0119, TASK-0122): an operation
//! not found reliable, and a path that does not exist or that the host
//! user cannot reach, which the sandbox reports refused whatever the
//! policy says (so a file a session would have created, until it exists).
//! Those are said to be unknown, never refused.

use super::*;
use crate::audit::denials::{self, Denial, Denials, Source};
use crate::probe::{Filter, Probe};

/// What the policy does with a recorded denial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Allowed,
    Refused,
    /// One of sv2's fixed denies refused it (`required:LINE`): no policy
    /// can allow it, so the sandbox is not asked.
    Never,
    Unknown(Why),
}

/// Why a denial cannot be answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// The sandbox's answer for the operation was not found reliable.
    Operation,
    /// A network operation not to a unix socket.
    Address,
    /// The path does not exist, or the host user cannot reach it.
    Unreachable,
    /// A file to create that does not exist, or that the host user cannot
    /// reach.
    NotCreated,
    /// No target was recorded.
    NoTarget,
    /// A write in the workspace, of a session whose file does not say
    /// which of it the session could write (`--write-scope`, `--write-dir`
    /// and `--write-repo` narrow it).
    WriteScope,
}

impl Why {
    fn text(&self, operation: &str) -> String {
        match self {
            Why::Operation => format!("sv2 cannot ask the sandbox about {operation}"),
            Why::Address => {
                "sv2 can ask only about a connection to a unix socket, not to an address"
                    .to_string()
            }
            Why::Unreachable => {
                "the path does not exist, or you cannot reach it, so the sandbox cannot be asked"
                    .to_string()
            }
            Why::NotCreated => {
                "the file does not exist, or you cannot reach it, and the sandbox can be asked about creating a file only where one exists"
                    .to_string()
            }
            Why::NoTarget => "no target was recorded".to_string(),
            Why::WriteScope => {
                "the file does not say which directories of the workspace the session could write (saved by an older sv2): save it again"
                    .to_string()
            }
        }
    }
}

/// The operations whose answers TASK-0119 and TASK-0122 found to be the
/// real operation's, and the filter of each one's target. A
/// `file-read-metadata` denial names the object refused, a symbolic link
/// itself when its rule refused the link, so it is asked about as is.
pub(super) const ASKED: &[(&str, Filter)] = &[
    ("mach-lookup", Filter::GlobalName),
    ("file-read-data", Filter::Path),
    ("file-read-metadata", Filter::Link),
    ("file-write-data", Filter::Path),
    ("file-write-create", Filter::Path),
    ("network-outbound", Filter::Path),
];

/// Whether the host user can reach `path`: stat(2), or lstat(2) for a
/// path asked about as is, resolves it, every directory on the way
/// searchable. Only the path is looked at.
fn reachable(path: &str, filter: Filter) -> bool {
    if filter == Filter::Link {
        std::fs::symlink_metadata(path).is_ok()
    } else {
        std::fs::metadata(path).is_ok()
    }
}

/// What to ask the sandbox about `d`, or why it cannot be asked.
pub(super) fn question(
    d: &Denial,
    reachable: &dyn Fn(&str, Filter) -> bool,
) -> Result<Filter, Why> {
    let filter = ASKED
        .iter()
        .find(|(op, _)| *op == d.operation)
        .map(|(_, f)| *f)
        .ok_or(Why::Operation)?;
    if d.target.is_empty() {
        return Err(Why::NoTarget);
    }
    if filter != Filter::GlobalName {
        let unreachable = if d.operation == "file-write-create" {
            Why::NotCreated
        } else {
            Why::Unreachable
        };
        if !d.target.starts_with('/') {
            return Err(if d.operation == "network-outbound" {
                Why::Address
            } else {
                unreachable
            });
        }
        if !reachable(&d.target, filter) {
            return Err(unreachable);
        }
    }
    Ok(filter)
}

/// Whether `target` is `dir` or below it.
fn under(target: &str, dir: &str) -> bool {
    target
        .strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The verdict on each denial, in order. `unknown_scope`: the workspace,
/// when which of it the session could write is not known, so that a write
/// in it cannot be told.
pub(super) fn verdicts(
    probe: &Probe,
    denials: &[Denial],
    reachable: &dyn Fn(&str, Filter) -> bool,
    unknown_scope: Option<&str>,
) -> Result<Vec<Verdict>, Error> {
    denials
        .iter()
        .map(|d| {
            if matches!(d.source, Source::Required(_)) {
                return Ok(Verdict::Never);
            }
            if unknown_scope
                .is_some_and(|ws| d.operation.starts_with("file-write") && under(&d.target, ws))
            {
                return Ok(Verdict::Unknown(Why::WriteScope));
            }
            match question(d, reachable) {
                Err(why) => Ok(Verdict::Unknown(why)),
                Ok(filter) => Ok(if probe.allows(&d.operation, filter, &d.target)? {
                    Verdict::Allowed
                } else {
                    Verdict::Refused
                }),
            }
        })
        .collect()
}

/// Render `items` for `profile` of this user, start the probe under it,
/// and judge each denial. `r` names it in an error. `writes`: the
/// directories of the workspace the session could write, as the helper
/// gave them (`SV_WRITE_N`); None when not known, and then a write in the
/// workspace cannot be told.
pub(super) fn judge(
    r: &Ref,
    items: &[Item],
    user: &str,
    profile: &str,
    vars: &Vars,
    writes: Option<&[String]>,
    denials: &[Denial],
) -> Result<Vec<Verdict>, Error> {
    if let Some(dirs) = writes {
        let bad = dirs.is_empty()
            || dirs.len() > sv2_common::MAX_WRITE_DIRS
            || dirs
                .iter()
                .any(|d| !sv2_common::valid_write_dir(d, &vars.workspace));
        if bad {
            return Err(Error::new(
                format!(
                    "the session's directories to write are not all in the workspace of profile '{profile}' ({})",
                    vars.workspace
                ),
                Obelus("stray compass"),
            ));
        }
    }
    let kept = Kept {
        name: render_name(r),
        items: checked_items(r, items),
    };
    let text = policy::render(&kept, vars, &[])?;
    let scratch = tempdir("sv2-policy-replay")?;
    let path = scratch.join("profile.sb");
    let result = (|| {
        std::fs::write(&path, &text).map_err(|e| {
            Error::new(
                format!("{}: {e}", path.display()),
                Obelus("wistful stenographer"),
            )
        })?;
        // As the helper gives them: the tag, of a load test, and the
        // directories to write in, the session's own (else the workspace,
        // whose writes are then not told).
        let mut params = tag_params(user, profile, LOAD_TEST_SESSION_ID).to_vec();
        let whole = [vars.workspace.clone()];
        for (i, d) in writes.unwrap_or(&whole).iter().enumerate() {
            params.push("-D".to_string());
            params.push(format!("{}{i}={d}", sv2_common::PROFILE_PARAM_WRITE));
        }
        let what = if r.is_component() {
            format!("{DEFAULT_POLICY} with {r} in it")
        } else {
            r.to_string()
        };
        let probe = Probe::start(&path, &params, &what)?;
        let unknown = writes.is_none().then_some(vars.workspace.as_str());
        let v = verdicts(&probe, denials, &reachable, unknown)?;
        probe.finish()?;
        Ok(v)
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

/// `s` on one line, safe to print: control characters as escapes, and
/// the characters that turn text around or hide it left out. A target
/// and a file name come from a session.
fn printable(s: &[u8]) -> String {
    crate::report::escaped(s)
        .chars()
        .filter(|c| {
            !matches!(c,
                '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}'
                | '\u{FEFF}')
        })
        .collect()
}

fn shown_path(file: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    printable(file.as_os_str().as_bytes())
}

/// A denial on one line, what the session chose made safe to print.
fn shown_denial(d: &Denial) -> String {
    let target: String = printable(d.target.as_bytes()).chars().take(400).collect();
    if target.is_empty() {
        d.operation.clone()
    } else {
        format!("{} {target}", d.operation)
    }
}

/// What refused it when it was recorded.
fn recorded_rule(source: &Source, policy: Option<&str>) -> String {
    match source {
        Source::Unlisted => "no rule allowed it".to_string(),
        Source::Required(line) => format!("one of sv2's fixed denies (line {line})"),
        Source::Builtin { name, line } => {
            let reference = BUILTINS
                .iter()
                .find(|b| b.name == *name)
                .map_or(*name, |b| b.reference);
            format!("a deny of {reference}, line {line}")
        }
        Source::Policy(line) => match policy {
            Some(p) => format!("a deny of the policy {p}, rule {line}"),
            None => format!("a deny of the session's policy, rule {line}"),
        },
    }
}

/// What is printed: a block of counts, then the denials still refused,
/// and those that cannot be answered.
pub(super) fn report(
    reference: &str,
    file: &Path,
    saved: &Denials,
    v: &[Verdict],
) -> (Block, Vec<String>) {
    let n = |want: fn(&Verdict) -> bool| v.iter().filter(|x| want(x)).count();
    let allowed = n(|x| *x == Verdict::Allowed);
    let refused = n(|x| *x == Verdict::Refused);
    let never = n(|x| *x == Verdict::Never);
    let unknown = n(|x| matches!(x, Verdict::Unknown(_)));
    let mut block = Block::new("Replay policy", reference)
        .field(
            "denials",
            Value::new()
                .count(saved.denials.len().to_string())
                .plain(format!(
                    " distinct, of session {} (profile {}), from ",
                    saved.session, saved.profile
                ))
                .path(shown_path(file)),
        )
        .field(
            "allowed",
            Value::new().count(allowed.to_string()).plain(" now"),
        )
        .field(
            "refused",
            Value::new().count(refused.to_string()).plain(" still"),
        );
    if never > 0 {
        block.push(
            "never",
            Value::new()
                .count(never.to_string())
                .plain(" refused by sv2's fixed denies, which no policy can undo"),
        );
    }
    if unknown > 0 {
        block.push(
            "unknown",
            Value::new()
                .count(unknown.to_string())
                .plain(" that sv2 cannot tell, listed below"),
        );
    }
    let mut out = Vec::new();
    let pairs = || saved.denials.iter().zip(v.iter());
    if refused > 0 {
        out.push(String::new());
        out.push("Still refused:".to_string());
        for (d, _) in pairs().filter(|(_, x)| **x == Verdict::Refused) {
            out.push(format!("  {}", shown_denial(d)));
            out.push(format!(
                "    when recorded: {}",
                recorded_rule(&d.source, saved.policy.as_deref())
            ));
        }
    }
    if unknown > 0 {
        out.push(String::new());
        out.push("Cannot tell:".to_string());
        for (d, x) in pairs() {
            if let Verdict::Unknown(why) = x {
                out.push(format!("  {}", shown_denial(d)));
                out.push(format!("    {}", why.text(&d.operation)));
            }
        }
    }
    (block, out)
}

/// `sv2 policy check NAME --replay FILE`.
pub fn check_replay(reference: &str, file: &Path) -> ExitCode {
    let result = (|| -> Result<(Block, Vec<String>), Error> {
        let saved = denials::read(file)?;
        let me = crate::accounts::by_uid(crate::accounts::uid())
            .ok_or_else(|| Error::new("who am I?", Obelus("forgetful periscope")))?;
        let user = me.name.to_string_lossy().into_owned();
        if saved.host_user != user {
            return Err(Error::new(
                format!(
                    "{} holds the denials of a session of {}, not of yours; replay them as that user",
                    shown_path(file),
                    saved.host_user
                ),
                Obelus("borrowed periscope"),
            ));
        }
        let r = parse_ref(reference)?;
        let placed = placed_of(&Store::open()?, &r)?;
        validated(&r, &placed, &saved.profile)?;
        let vars = vars_for(&saved.profile)?;
        let v = judge(
            &r,
            &items(&placed),
            &user,
            &saved.profile,
            &vars,
            saved.write_dirs.as_deref(),
            &saved.denials,
        )?;
        Ok(report(reference, file, &saved, &v))
    })();
    match result {
        Ok((block, lines)) => {
            crate::said::print(&[block], crate::report::Stream::Out);
            let mut out = std::io::stdout().lock();
            for l in lines {
                let _ = writeln!(out, "{l}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn denial(operation: &str, target: &str, source: Source) -> Denial {
        Denial {
            operation: operation.to_string(),
            target: target.to_string(),
            source,
            count: 1,
        }
    }

    /// A policy of the user's that allows one of two files and one Mach
    /// name, replayed against what sv2/default refused: one allowed and
    /// one still refused of each kind the sandbox is asked about, one no
    /// policy can allow, and those it cannot tell.
    #[test]
    fn replays_allowed_refused_never_and_unknown() {
        // In the host's home, which sv2/default refuses; temporary files
        // it lets a session read.
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let dir = home
            .join("Library/Caches")
            .join(format!("sv2-replay-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let (ok, no) = (dir.join("ok"), dir.join("no"));
        std::fs::write(&ok, "x").unwrap();
        std::fs::write(&no, "x").unwrap();
        let path = |p: &Path| p.display().to_string();
        let text = format!(
            "(include \"sv2/default\")\n(allow file-read* (literal \"{}\"))\n(allow mach-lookup (global-name \"org.example.replay-ok\"))\n(allow file-write* (literal \"{}\"))\n",
            path(&ok),
            path(&ok)
        );
        let items = policy::parse(&text).unwrap();
        let vars = Vars {
            workspace_root: "/Users/sandvault".into(),
            workspace_user_dir: "/Users/sandvault/pat".into(),
            workspace: "/Users/sandvault/pat/work".into(),
            home: "/Users/sv2-pat-work".into(),
            uid: None,
        };
        let denials = vec![
            denial("file-read-data", &path(&ok), Source::Unlisted),
            denial("file-read-data", &path(&no), Source::Unlisted),
            denial("mach-lookup", "org.example.replay-ok", Source::Unlisted),
            denial("mach-lookup", "org.example.replay-no", Source::Unlisted),
            denial("file-write-data", "/dev/disk0", Source::Required(7)),
            denial(
                "file-read-data",
                &path(&dir.join("missing")),
                Source::Unlisted,
            ),
            denial(
                "file-write-create",
                &path(&dir.join("new")),
                Source::Unlisted,
            ),
            denial("network-outbound", "1.2.3.4:443", Source::Unlisted),
            denial("process-exec", "", Source::Unlisted),
            denial("file-read-metadata", &path(&ok), Source::Unlisted),
            denial("file-read-metadata", &path(&no), Source::Unlisted),
            denial("file-write-create", &path(&ok), Source::Unlisted),
            denial("file-write-create", &path(&no), Source::Unlisted),
            denial(
                "file-read-metadata",
                &path(&dir.join("missing")),
                Source::Unlisted,
            ),
        ];
        let v = judge(
            &Ref::parse("mine").unwrap(),
            &items,
            "pat",
            "work",
            &vars,
            None,
            &denials,
        )
        .unwrap();
        assert_eq!(
            v,
            [
                Verdict::Allowed,
                Verdict::Refused,
                Verdict::Allowed,
                Verdict::Refused,
                Verdict::Never,
                Verdict::Unknown(Why::Unreachable),
                Verdict::Unknown(Why::NotCreated),
                Verdict::Unknown(Why::Address),
                Verdict::Unknown(Why::Operation),
                Verdict::Allowed,
                Verdict::Refused,
                Verdict::Allowed,
                Verdict::Refused,
                Verdict::Unknown(Why::Unreachable),
            ]
        );
        // Without the rules, the sandbox refuses both that were allowed.
        let items = policy::parse("(include \"sv2/default\")\n").unwrap();
        let v = judge(
            &Ref::parse("mine").unwrap(),
            &items,
            "pat",
            "work",
            &vars,
            None,
            &denials[..4],
        )
        .unwrap();
        assert_eq!(v, vec![Verdict::Refused; 4]);
        let saved = Denials {
            session: "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D".into(),
            host_user: "pat".into(),
            profile: "work".into(),
            policy: Some("mine".into()),
            write_dirs: None,
            denials: denials[..2].to_vec(),
        };
        let (block, lines) = report(
            "mine",
            Path::new("/tmp/d.json"),
            &saved,
            &[Verdict::Allowed, Verdict::Refused],
        );
        let shown = crate::said::lines(&[block], false).join("\n");
        assert!(shown.contains("allowed:"), "{shown}");
        assert!(!shown.contains("unknown"), "{shown}");
        assert_eq!(
            lines,
            [
                String::new(),
                "Still refused:".to_string(),
                format!("  file-read-data {}", path(&no)),
                "    when recorded: no rule allowed it".to_string(),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A session that could write one directory of the workspace (as
    /// --write-dir gives it) was refused a write in another: replayed with
    /// its own directories, that write is still refused and the other
    /// allowed; from a file that does not say, both cannot be told, never
    /// allowed.
    #[test]
    fn replays_writes_with_the_sessions_own_scope() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let ws = home
            .join("Library/Caches")
            .join(format!("sv2-replay-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(ws.join("a")).unwrap();
        std::fs::create_dir_all(ws.join("b")).unwrap();
        let ws = ws.canonicalize().unwrap();
        let (a, b) = (ws.join("a/f"), ws.join("b/f"));
        std::fs::write(&a, "x").unwrap();
        std::fs::write(&b, "x").unwrap();
        let path = |p: &Path| p.display().to_string();
        let vars = Vars {
            workspace_root: path(ws.parent().unwrap()),
            workspace_user_dir: path(ws.parent().unwrap()),
            workspace: path(&ws),
            home: "/Users/sv2-pat-work".into(),
            uid: None,
        };
        let items = policy::parse("(include \"sv2/default\")\n").unwrap();
        let denials = vec![
            denial("file-write-data", &path(&a), Source::Unlisted),
            denial("file-write-data", &path(&b), Source::Unlisted),
        ];
        let run = |writes: Option<&[String]>| {
            judge(
                &Ref::parse("mine").unwrap(),
                &items,
                "pat",
                "work",
                &vars,
                writes,
                &denials,
            )
        };
        let only_a = [path(&ws.join("a"))];
        assert_eq!(
            run(Some(&only_a)).unwrap(),
            [Verdict::Allowed, Verdict::Refused]
        );
        // The whole workspace, as a session without a narrower scope.
        let whole = [path(&ws)];
        assert_eq!(
            run(Some(&whole)).unwrap(),
            [Verdict::Allowed, Verdict::Allowed]
        );
        assert_eq!(
            run(None).unwrap(),
            [
                Verdict::Unknown(Why::WriteScope),
                Verdict::Unknown(Why::WriteScope)
            ]
        );
        // A directory outside the workspace is refused, not passed on.
        assert!(run(Some(&["/tmp".to_string()])).is_err());
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn asks_only_what_the_spikes_found_reliable() {
        let yes = |_: &str, _: Filter| true;
        let no = |_: &str, _: Filter| false;
        let d = |op: &str, t: &str| denial(op, t, Source::Unlisted);
        assert_eq!(
            question(&d("mach-lookup", "com.x"), &no),
            Ok(Filter::GlobalName)
        );
        assert_eq!(question(&d("file-read-data", "/x"), &yes), Ok(Filter::Path));
        assert_eq!(
            question(&d("file-read-data", "/x"), &no),
            Err(Why::Unreachable)
        );
        assert_eq!(
            question(&d("file-write-data", "x"), &yes),
            Err(Why::Unreachable)
        );
        assert_eq!(
            question(&d("network-outbound", "/s"), &yes),
            Ok(Filter::Path)
        );
        assert_eq!(
            question(&d("network-outbound", "*:443"), &yes),
            Err(Why::Address)
        );
        assert_eq!(question(&d("mach-lookup", ""), &yes), Err(Why::NoTarget));
        // Metadata is asked of a symbolic link itself, as the log names it.
        assert_eq!(
            question(&d("file-read-metadata", "/x"), &yes),
            Ok(Filter::Link)
        );
        assert_eq!(
            question(&d("file-read-metadata", "/x"), &no),
            Err(Why::Unreachable)
        );
        // Creating is asked only of a file that exists.
        assert_eq!(
            question(&d("file-write-create", "/x"), &yes),
            Ok(Filter::Path)
        );
        assert_eq!(
            question(&d("file-write-create", "/x"), &no),
            Err(Why::NotCreated)
        );
        for op in ["file-read*", "file-write-unlink", "sysctl-read"] {
            assert_eq!(question(&d(op, "/x"), &yes), Err(Why::Operation), "{op}");
        }
    }

    /// A target a session chose is printed on one line, as escapes.
    #[test]
    fn a_target_prints_on_one_line() {
        let d = denial("file-read-data", "/a\nb\u{202E}c", Source::Unlisted);
        assert_eq!(shown_denial(&d), "file-read-data /a\\nbc");
    }
}
