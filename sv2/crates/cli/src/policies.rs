//! Policies and components, as the host user has them, and the commands
//! that set a profile's policy and manage the files
//! (website/site/content/docs/sv2/policies.md).
//!
//! Every one is named by a reference that says whose it is and what
//! (sv2_common::policy::Ref):
//!
//! | | policy | component |
//! |---|---|---|
//! | built in | `sv2/NAME` | `sv2/component/NAME` |
//! | yours | `NAME` | `component/NAME` |
//! | a definition's | | `agent/NAME`, `browser/NAME` |
//!
//! The user's are files in `~/.config/sandvault2/policies/NAME.sb` and
//! `~/.config/sandvault2/components/NAME.sb`. A name of the user's has no
//! `/`, so it never means a built-in, whatever sv2 adds later; and the kind
//! is in the name wherever it is written.
//!
//! The parser is sv2_common::policy, which the helper uses too: here it
//! reports the line of a mistake, there it decides. The helper never opens
//! a file of the host user's: `sv2` reads the policy, replaces includes of
//! the user's own, and sends the text on standard input.

use std::io::{IsTerminal, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sv2_common::policy::{
    self, builtin, expand_placed, Caveat, Item, Kept, Kind, Origin, Placed, Ref, Vars, BUILTINS,
    DEFAULT_IOS_POLICY, DEFAULT_POLICY, IOS_SIMULATOR_COMPONENT, IOS_STUB_COMPONENT,
    MAX_POLICY_BYTES, REF_FORMS, SSH_LOGIN_KEY,
};
use sv2_common::Error;
use sv2_common::{
    account_name, home_path, kept_policy_file, tag_params, workspace_path, workspace_user_dir,
    Obelus, DEFAULT_PROFILE, LOAD_TEST_SESSION_ID, WORKSPACE_ROOT,
};

use crate::agent::{self, refuse_if_sandbox_writable_as, DefKind, Guarded, Sources};
use crate::said::{Block, Field, Value};
use crate::wizard;
use crate::{fail, list_profiles, ProfileLine};

mod replay;
pub use replay::check_replay;

// ---------------------------------------------------------------------------
// The user's files
// ---------------------------------------------------------------------------

/// The directory that holds `policies/` and `components/`.
/// `SV_POLICY_ROOT` puts it elsewhere, for the integration suite, which
/// must not touch the configuration of whoever runs it.
fn root() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("SV_POLICY_ROOT") {
        let d = PathBuf::from(d);
        return d.is_absolute().then_some(d);
    }
    crate::passwd_home().map(|h| h.join(".config/sandvault2"))
}

fn dir_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Policy => "policies",
        Kind::Component => "components",
    }
}

/// Where a reference of the user's is, as the user would write it.
fn shown(r: &Ref) -> String {
    debug_assert!(!r.is_definition());
    format!("~/.config/sandvault2/{}/{}.sb", dir_name(r.kind), r.name)
}

/// The user's two directories, each resolved and examined once: no sandbox
/// can change it or anything in it. A directory that does not exist is
/// None.
struct Store {
    root: Option<PathBuf>,
    policies: Option<PathBuf>,
    components: Option<PathBuf>,
    /// The definitions, some of which bring rules of their own. Each is
    /// examined as it is read, as when it is run.
    agents: Sources,
    browsers: Sources,
}

impl Store {
    fn open() -> Result<Store, Error> {
        let root = root();
        let trusted = |kind| -> Result<Option<PathBuf>, Error> {
            let Some(dir) = root.as_ref().map(|r| r.join(dir_name(kind))) else {
                return Ok(None);
            };
            match dir.canonicalize() {
                Ok(resolved) => {
                    refuse_if_sandbox_writable_as(&resolved, &Guarded::POLICY)?;
                    Ok(Some(resolved))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(Error::new(
                    format!("{}: {e}", dir.display()),
                    Obelus("startled pelican"),
                )),
            }
        };
        Ok(Store {
            policies: trusted(Kind::Policy)?,
            components: trusted(Kind::Component)?,
            root,
            agents: Sources::locate(DefKind::Agent),
            browsers: Sources::locate(DefKind::Browser),
        })
    }

    /// A store of two directories as they are, and of the definitions in
    /// `agents` and `browsers` beside them, for tests.
    #[cfg(test)]
    fn at(root: &Path) -> Store {
        let dir = |kind| Some(root.join(dir_name(kind))).filter(|d| d.is_dir());
        Store {
            policies: dir(Kind::Policy),
            components: dir(Kind::Component),
            root: Some(root.to_path_buf()),
            agents: Sources {
                user: Some(root.join("agents")),
                builtin: None,
                kind: DefKind::Agent,
            },
            browsers: Sources {
                user: Some(root.join("browsers")),
                builtin: None,
                kind: DefKind::Browser,
            },
        }
    }

    /// The rules the definition of `r` brings, and where it was found; None
    /// when it brings none.
    fn definition_rules(&self, r: &Ref) -> Result<Option<(String, agent::Origin)>, Error> {
        let (origin, rules) = if r.origin == Origin::Browser {
            let b = crate::browser::load(&self.browsers, &r.name)?;
            (b.origin, b.sandbox)
        } else {
            let d = self.agents.load(&r.name)?;
            (d.origin, d.sandbox)
        };
        Ok(rules.map(|text| (text, origin)))
    }

    /// Every definition that brings rules: its reference, where it was
    /// found and the rules. One that cannot be read is left out: `sv2
    /// doctor` has the reason.
    fn definitions(&self) -> Vec<(Ref, agent::Origin, String)> {
        [
            (Origin::Agent, &self.agents),
            (Origin::Browser, &self.browsers),
        ]
        .into_iter()
        .flat_map(|(origin, sources)| sources.names().into_iter().map(move |name| (origin, name)))
        .filter_map(|(origin, name)| {
            let r = Ref {
                origin,
                kind: Kind::Component,
                name,
            };
            let (text, from) = self.definition_rules(&r).ok()??;
            Some((r, from, text))
        })
        .collect()
    }

    fn dir(&self, kind: Kind) -> Option<&PathBuf> {
        match kind {
            Kind::Policy => self.policies.as_ref(),
            Kind::Component => self.components.as_ref(),
        }
    }

    /// The file of a reference of the user's, when its directory exists.
    fn path(&self, r: &Ref) -> Option<PathBuf> {
        self.dir(r.kind).map(|d| d.join(format!("{}.sb", r.name)))
    }

    /// The directory for `kind`, made if need be, then examined as `open`
    /// does.
    fn ensure_dir(&mut self, kind: Kind) -> Result<PathBuf, Error> {
        if let Some(d) = self.dir(kind) {
            return Ok(d.clone());
        }
        let root = self.root.clone().ok_or_else(|| {
            Error::new(
                "cannot find your home directory",
                Obelus("wistful chandelier"),
            )
        })?;
        let dir = root.join(dir_name(kind));
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|e| {
                Error::new(
                    format!("{}: {e}", dir.display()),
                    Obelus("fastidious clarinet"),
                )
            })?;
        let resolved = dir.canonicalize().map_err(|e| {
            Error::new(
                format!("{}: {e}", dir.display()),
                Obelus("unflappable snorkel"),
            )
        })?;
        refuse_if_sandbox_writable_as(&resolved, &Guarded::POLICY)?;
        match kind {
            Kind::Policy => self.policies = Some(resolved.clone()),
            Kind::Component => self.components = Some(resolved.clone()),
        }
        Ok(resolved)
    }

    /// The text of a reference of the user's; None when there is none. A
    /// file over the size a policy may be is refused unread. For a
    /// definition's, the rules it brings; none is an error of its own.
    fn read(&self, r: &Ref) -> Result<Option<String>, Error> {
        if r.is_definition() {
            return match self.definition_rules(r)? {
                Some((text, _)) => Ok(Some(text)),
                None => Err(Error::new(
                    format!("the definition of {r} brings no sandbox rules ([sandbox]), so there is nothing to include"),
                    Obelus("snazzy teapot"),
                )),
            };
        }
        let Some(path) = self.path(r) else {
            return Ok(None);
        };
        let meta = match path.symlink_metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(Error::new(
                    format!("{}: {e}", path.display()),
                    Obelus("frazzled lighthouse"),
                ))
            }
        };
        if !meta.file_type().is_file() {
            return Err(Error::new(
                format!("{} is not a plain file", path.display()),
                Obelus("meandering unicycle"),
            ));
        }
        if meta.len() > MAX_POLICY_BYTES as u64 {
            return Err(Error::new(
                format!(
                    "{} is larger than a policy may be ({} KiB)",
                    path.display(),
                    MAX_POLICY_BYTES / 1024
                ),
                Obelus("restless badger"),
            ));
        }
        std::fs::read_to_string(&path).map(Some).map_err(|e| {
            Error::new(
                format!("{}: {e}", path.display()),
                Obelus("languid bumblebee"),
            )
        })
    }

    /// The user's references of one kind, sorted.
    fn refs(&self, kind: Kind) -> Vec<Ref> {
        let Some(dir) = self.dir(kind) else {
            return Vec::new();
        };
        let mut refs: Vec<Ref> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let file = e.file_name().into_string().ok()?;
                let name = file.strip_suffix(".sb")?;
                let r = Ref::parse(&match kind {
                    Kind::Policy => name.to_string(),
                    Kind::Component => format!("component/{name}"),
                })?;
                (!r.is_builtin()).then_some(r)
            })
            .collect();
        refs.sort_by(|a, b| a.name.cmp(&b.name));
        refs
    }

    /// Every reference of the user's: policies, then components.
    fn all_refs(&self) -> Vec<Ref> {
        let mut all = self.refs(Kind::Policy);
        all.extend(self.refs(Kind::Component));
        all
    }

    /// `expand_user_includes` over the files, with `replacing` (a text) read
    /// in place of the file of `r`. For tests: the commands need the places.
    #[cfg(test)]
    fn expand(&self, r: &Ref, replacing: Option<&str>) -> Result<Vec<Item>, Error> {
        Ok(items(&self.expand_placed(r, replacing)?))
    }

    /// As `expand`, each item with the file it is in and the findings
    /// accepted for it, for `validated`.
    fn expand_placed(&self, r: &Ref, replacing: Option<&str>) -> Result<Vec<Placed>, Error> {
        let me = r.to_string();
        let read = |s: &str| -> Result<Option<String>, Error> {
            if s == me {
                if let Some(text) = replacing {
                    return Ok(Some(text.to_string()));
                }
            }
            match Ref::parse(s) {
                Some(other) => self.read(&other),
                None => Ok(None),
            }
        };
        expand_placed(&me, &read).map_err(Error::from)
    }

    /// The caveats of `r` (`policy::caveats`): of its own text and of
    /// everything it includes.
    fn caveats(&self, r: &Ref) -> Result<Vec<Caveat>, Error> {
        let read = |s: &str| -> Result<Option<String>, Error> {
            match Ref::parse(s) {
                Some(other) if !other.is_builtin() => self.read(&other),
                _ => Ok(None),
            }
        };
        policy::caveats(&r.to_string(), &read).map_err(Error::from)
    }
}

// ---------------------------------------------------------------------------
// Caveats
// ---------------------------------------------------------------------------

/// `--no-policy-warnings`: no caveats are printed when a profile is given
/// a policy. Set once, by `main`, before any command runs.
static NO_POLICY_WARNINGS: AtomicBool = AtomicBool::new(false);

/// The option that leaves out the caveats, as `sv2` takes it.
pub const NO_POLICY_WARNINGS_FLAG: &str = "--no-policy-warnings";

pub fn set_policy_warnings(on: bool) {
    NO_POLICY_WARNINGS.store(!on, Ordering::Relaxed);
}

fn policy_warnings() -> bool {
    !NO_POLICY_WARNINGS.load(Ordering::Relaxed)
}

/// How wide a caveat's lines are: with the column values start at, 80.
const CAVEAT_WIDTH: usize = 64;

/// `text` in lines of at most `width` characters, broken between words; a
/// word longer than that has a line of its own.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// What to say of the caveats of `policy`: a block with one field a
/// caveat, and whose it is when it comes from an include. None when there
/// are none. `note` goes after the policy's name.
fn caveats_block(policy: &str, caveats: &[Caveat], note: &str) -> Option<Block> {
    if caveats.is_empty() {
        return None;
    }
    let mut block = Block::new("Caveats of policy", policy).note(note);
    for c in caveats {
        let mut lines: Vec<Value> = wrap(&c.text, CAVEAT_WIDTH)
            .into_iter()
            .map(|l| Value::new().add(crate::said::Look::Warn, l))
            .collect();
        if c.from != policy {
            lines.push(Value::new().dim(format!("(from {})", c.from)));
        }
        block.fields.push(Field {
            key: "caveat".into(),
            lines,
        });
    }
    Some(block)
}

/// The caveats to print once a profile has been given `kept`: None when
/// there are none, or `--no-policy-warnings` was given.
fn caveats_on_set(kept: &Kept) -> Result<Option<Block>, Error> {
    if !policy_warnings() {
        return Ok(None);
    }
    let r = parse_ref(&kept.name)?;
    // A built-in's are sv2's own: no file of the user's is read.
    let caveats = if r.is_builtin() {
        policy::caveats(&kept.name, &|_| Ok(None)).map_err(Error::from)?
    } else {
        Store::open()?.caveats(&r)?
    };
    Ok(caveats_block(
        &kept.name,
        &caveats,
        &format!("({NO_POLICY_WARNINGS_FLAG} leaves these out)"),
    ))
}

/// The items alone, as the helper is sent them.
fn items(placed: &[Placed]) -> Vec<Item> {
    placed.iter().map(|p| p.item.clone()).collect()
}

/// A reference, as written on the command line.
fn parse_ref(s: &str) -> Result<Ref, Error> {
    Ref::parse(s).ok_or_else(|| {
        Error::new(
            format!("'{s}' does not name a policy or component: write {REF_FORMS}"),
            Obelus("rickety lozenge"),
        )
    })
}

/// Why a reference finds nothing, with the built-in the user may have meant.
/// `obelus` is the caller's: each place that looks a reference up has its own.
fn not_found(r: &Ref, obelus: Obelus) -> Error {
    let what = if r.is_component() {
        "component"
    } else {
        "policy"
    };
    if r.is_builtin() {
        return Error::new(
            format!("sv2 has no {what} {r}; see: sv2 policy list"),
            obelus,
        );
    }
    let builtin_ref = format!("sv2/{r}");
    match builtin(&builtin_ref) {
        Some(_) => Error::new(
            format!(
                "you have no {what} {r} ({}); sv2's is {builtin_ref}",
                shown(r)
            ),
            obelus,
        ),
        None => Error::new(
            format!(
                "you have no {what} {r} ({}); see: sv2 policy list",
                shown(r)
            ),
            obelus,
        ),
    }
}

/// A reference as the helper is to keep it, with its items: a built-in as
/// an include of itself, so that it follows the helper at every upgrade;
/// one of the user's with includes of the user's others replaced. Each item
/// with where it was written.
fn placed_of(store: &Store, r: &Ref) -> Result<Vec<Placed>, Error> {
    let me = r.to_string();
    if r.is_builtin() {
        builtin(&me).ok_or_else(|| not_found(r, Obelus("bewildered platypus")))?;
        return Ok(vec![Placed {
            item: Item::Include {
                name: me.clone(),
                line: 1,
            },
            policy: me,
            accept: Vec::new(),
        }]);
    }
    if store.read(r)?.is_none() {
        return Err(not_found(r, Obelus("huffy inkwell")));
    }
    store.expand_placed(r, None)
}

/// The items of `placed_of`, alone.
fn items_of(store: &Store, r: &Ref) -> Result<Vec<Item>, Error> {
    Ok(items(&placed_of(store, r)?))
}

/// Where the item at `line` of a profile's kept policy was written: the
/// user's policy or component and its line there. None when the policy is
/// a built-in, or the user's files no longer expand to what is kept, so
/// that the line may be another's now (`sv2 audit`).
pub fn written_at(kept: &Kept, line: u32) -> Option<(String, u32)> {
    let r = Ref::parse(&kept.name).filter(|r| !r.is_builtin())?;
    let placed = placed_of(&Store::open().ok()?, &r).ok()?;
    if policy::to_text(&items(&placed)) != policy::to_text(&kept.items) {
        return None;
    }
    let line_of = |item: &Item| match item {
        Item::Include { line, .. } => *line,
        Item::Rule(r) => r.line,
    };
    let at = kept.items.iter().position(|i| line_of(i) == line)?;
    let p = placed.get(at)?;
    Some((p.policy.clone(), line_of(&p.item)))
}

/// A policy, ready to send to the helper: one a profile can have.
pub fn resolve(reference: &str) -> Result<Kept, Error> {
    let r = policy::check_settable(reference)?;
    Ok(Kept {
        name: r.to_string(),
        items: items_of(&Store::open()?, &r)?,
    })
}

/// The name in a rendered file's policy line: a component has none of its
/// own there, and is rendered as if it were the default policy.
fn render_name(r: &Ref) -> String {
    if r.is_component() {
        DEFAULT_POLICY.to_string()
    } else {
        r.to_string()
    }
}

/// What to say of the rules `policy::validate` will not let through, all of
/// them at once; None when there is none.
fn refusal(r: &Ref, errors: &[String]) -> Option<Error> {
    let (head, obelus) = match errors.len() {
        0 => return None,
        1 => (
            format!("{r} has a rule that does not do what it seems to:"),
            Obelus("fastidious dumpling"),
        ),
        n => (
            format!("{r} has {n} rules that do not do what they seem to:"),
            Obelus("gregarious spatula"),
        ),
    };
    // Shown, the obelus ends the first line: the last one ends with a mark
    // to copy into the policy (`;; sv2-accept: ...`).
    Some(Error::new(
        format!("{head}\n    {}", errors.join("\n    ")),
        obelus,
    ))
}

/// Read a policy for rules that another rule keeps from applying
/// (`policy::validate`, `sv2_common::shadow`), as it is rendered for
/// `profile`. A rule of the user's that does nothing is the error; a
/// built-in rule that one of the user's overrides is a note, said on
/// standard error.
fn validated(r: &Ref, placed: &[Placed], profile: &str) -> Result<(), Error> {
    let verdict = policy::validate(&render_name(r), placed, &vars_for(profile)?)?;
    if !verdict.notes.is_empty() {
        let mut b = Block::new("Note", "");
        for note in &verdict.notes {
            b.more("rule", note.as_str());
        }
        crate::said::say(&b);
    }
    refusal(r, &verdict.errors).map_or(Ok(()), Err)
}

/// A policy for `profile`, read (`validated`) and ready to send to the
/// helper.
fn resolve_for(profile: &str, reference: &str) -> Result<Kept, Error> {
    let r = policy::check_settable(reference)?;
    let placed = placed_of(&Store::open()?, &r)?;
    validated(&r, &placed, profile)?;
    Ok(Kept {
        name: r.to_string(),
        items: items(&placed),
    })
}

// ---------------------------------------------------------------------------
// Setting a profile's policy
// ---------------------------------------------------------------------------

/// Run a helper verb that takes a policy on standard input; the blocks it
/// told.
fn call_with_policy(verb: &str, args: &[&str], kept: &Kept) -> Result<Vec<Block>, ExitCode> {
    let mut args = args.to_vec();
    args.push(&kept.name);
    let text = policy::to_text(&kept.items);
    crate::call_with(verb, &args, Some(text.as_bytes()))
}

/// `sv2 profile add NAME --policy POLICY`; the blocks the helper told,
/// with what the policy grants of the simulator, and the policy's caveats
/// to say after them (`caveats_on_set`).
pub fn profile_add(
    profile: &str,
    reference: &str,
) -> Result<(Vec<Block>, Option<Block>), ExitCode> {
    let kept = resolve_for(profile, reference).map_err(|e| fail(&e))?;
    // Read before the profile is given the policy: a caveat that cannot be
    // read stops it from being set.
    let caveats = caveats_on_set(&kept).map_err(|e| fail(&e))?;
    let mut blocks = call_with_policy("profile-add", &[profile], &kept)?;
    if let (Some(b), Some(v)) = (blocks.first_mut(), simulator_value(&kept)) {
        b.fields.push(v);
    }
    Ok((blocks, caveats))
}

/// What a policy with the iOS simulator's rule grants, said when it is set
/// on a profile: the rule is in every session of it from then on, and what
/// the simulator runs is not held by the sandbox profile.
fn simulator_value(kept: &Kept) -> Option<Field> {
    kept.includes(IOS_SIMULATOR_COMPONENT).then(|| Field {
        key: "simulator".into(),
        lines: vec![
            Value::new().plain("every session can run it, as the sandbox account"),
            Value::new().dim(format!("(outside the sandbox: policy {}", kept.name)),
            Value::new().dim("does not bind the simulator or its apps)"),
        ],
    })
}

/// A profile, and how many of its processes still run.
pub type Running = (ProfileLine, usize);

/// What `profile_set` did: the fields of what it says (the policy, before
/// and now), the profile with how many of its processes still run under
/// the policy it had, and the policy's caveats, to say after the rest.
pub struct PolicySet {
    pub fields: Vec<Field>,
    pub running: Option<Running>,
    pub caveats: Option<Block>,
}

/// `sv2 profile set NAME --policy POLICY`.
pub fn profile_set(profile: &str, reference: &str) -> Result<PolicySet, ExitCode> {
    let kept = resolve_for(profile, reference).map_err(|e| fail(&e))?;
    let caveats = caveats_on_set(&kept).map_err(|e| fail(&e))?;
    let before = list_profiles()
        .ok()
        .and_then(|ps| ps.into_iter().find(|p| p.name == profile));
    let told = call_with_policy("profile-set", &[profile], &kept)?;
    let was = before.as_ref().map(|p| p.policy.clone());
    let value = match was {
        Some(was) if was == kept.name => Value::new().name(kept.name.as_str()).dim(" (unchanged)"),
        Some(was) => Value::new()
            .dim(format!("{was} →"))
            .plain(" ")
            .name(kept.name.as_str()),
        None => Value::new().name(kept.name.as_str()),
    };
    let mut fields = vec![Field {
        key: "policy".into(),
        lines: vec![value],
    }];
    // The helper's own word on what sshd now does, as `profile add` shows it.
    fields.extend(
        told.into_iter()
            .flat_map(|b| b.fields)
            .filter(|f| f.key == SSH_LOGIN_KEY),
    );
    fields.extend(simulator_value(&kept));
    let running = before.and_then(|p| {
        let n = process_count(&p.account);
        (n > 0).then_some((p, n))
    });
    Ok(PolicySet {
        fields,
        running,
        caveats,
    })
}

/// How many processes an account has.
fn process_count(account: &str) -> usize {
    let out = Command::new("/bin/ps")
        .args(["-U", account, "-o", "pid="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    out.map(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count()
    })
    .unwrap_or_default()
}

/// The `running` field of what `profile set` says: `running` processes
/// of `p` that keep the policy it had, and how to list them.
pub fn running_field(p: &ProfileLine, running: usize) -> Field {
    let (s, have) = if running == 1 {
        ("", "has")
    } else {
        ("es", "have")
    };
    Field {
        key: "running".into(),
        lines: vec![
            Value::new()
                .count(running.to_string())
                .plain(format!(" process{s} still {have} the old policy")),
            Value::new().dim(format!("(`ps -U {} -o pid,command` lists them)", p.account)),
        ],
    }
}

/// A process keeps the rules it started under, and a tmux server outlives
/// its session: after `running_value` has said how many still run, say
/// how to list them, and on a terminal offer to end them.
pub fn offer_to_stop(p: &ProfileLine, running: usize) -> ExitCode {
    let left = |b: Block| {
        crate::said::say(
            &b.field(
                "processes",
                Value::new()
                    .count(running.to_string())
                    .plain(" keep the old policy until they end"),
            ),
        );
    };
    if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
        left(Block::new("Left running", ""));
        return ExitCode::SUCCESS;
    }
    if !ask(&format!(
        "End every process of profile '{}' now? [y/N] ",
        p.name
    )) {
        left(Block::new("Left running", ""));
        return ExitCode::SUCCESS;
    }
    match crate::call("profile-stop", &[&p.name]) {
        Ok(blocks) => {
            crate::said::say_all(&blocks);
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

/// A yes or no from the terminal; no unless the answer starts with y.
fn ask(question: &str) -> bool {
    eprint!("{question}");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() {
        return false;
    }
    answer.trim_start().to_ascii_lowercase().starts_with('y')
}

// ---------------------------------------------------------------------------
// Whether a profile has what the file says
// ---------------------------------------------------------------------------

/// The policy the helper keeps for a profile: `sv2/default` for one from
/// before policies.
pub fn kept_for(p: &ProfileLine) -> Result<Kept, Error> {
    let user = host_user_of(p).ok_or_else(|| {
        Error::new(
            "its account has an unexpected name",
            Obelus("cranky earwig"),
        )
    })?;
    let path = kept_policy_file(&user, &p.name);
    match std::fs::read_to_string(&path) {
        Ok(text) => Kept::parse(&text).map_err(|e| e.context(|m| format!("{path}: {m}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default_policy()),
        Err(e) => Err(Error::new(
            format!("{path}: {e}"),
            Obelus("hasty porcupine"),
        )),
    }
}

/// `sv2-USER-PROFILE` without its ends.
fn host_user_of(p: &ProfileLine) -> Option<String> {
    p.account
        .strip_prefix("sv2-")?
        .strip_suffix(&format!("-{}", p.name))
        .map(str::to_string)
}

/// What to say of a profile's policy that may not be what the user wants:
/// one that includes the stub that `sv2 run --ios` needed, and one whose
/// file no longer says what was applied to the profile, each with the
/// command that puts it right. Nothing when the policy is a built-in one
/// and the profile has it as it is.
pub fn drift(p: &ProfileLine) -> Vec<String> {
    let kept = match kept_for(p) {
        Ok(k) => k,
        Err(e) => {
            return vec![format!(
                "the policy of profile '{}' cannot be read: {}",
                p.name,
                e.shown()
            )]
        }
    };
    let mut lines: Vec<String> = stub_line(&p.name, &kept).into_iter().collect();
    lines.extend(moved_lines(&p.name, &kept));
    lines.extend(file_drift(p, &kept));
    lines
}

/// A policy of the user's made for `sv2 run --ios` includes
/// sv2/component/ios, which grants nothing since the simulator's rule moved
/// to sv2/component/simulator: it loads, and the user is told here what
/// to change rather than given the simulator in every session unasked.
fn stub_line(profile: &str, kept: &Kept) -> Option<String> {
    (kept.includes(IOS_STUB_COMPONENT) && !kept.includes(IOS_SIMULATOR_COMPONENT)).then(|| format!(
        "policy {0} of profile '{profile}' includes {IOS_STUB_COMPONENT}, which no longer gives the iOS simulator. For the simulator in every session of the profile, include {IOS_SIMULATOR_COMPONENT} in its place, then run: sv2 profile set {profile} --policy {0} (or set {DEFAULT_IOS_POLICY}); without it, take the include out",
        kept.name
    ))
}

/// A policy that includes a component whose rules are now elsewhere, and
/// which allows nothing itself (`Builtin::moved_to`): what to include.
fn moved_lines(profile: &str, kept: &Kept) -> Vec<String> {
    BUILTINS
        .iter()
        .filter(|b| kept.includes(b.reference))
        .filter_map(|b| Some((b.reference, b.moved_to()?)))
        .map(|(old, new)| format!(
            "policy {0} of profile '{profile}' includes {old}, which no longer allows anything: its rules are now {new}. Include {new} in its place, then run: sv2 profile set {profile} --policy {0}",
            kept.name
        ))
        .collect()
}

/// When the file of a profile's policy no longer says what was applied to
/// the profile: what to say, with the command that applies it. None when
/// they agree, or the policy is a built-in one.
fn file_drift(p: &ProfileLine, kept: &Kept) -> Option<String> {
    if Ref::parse(&kept.name).is_some_and(|r| r.is_builtin()) {
        return None;
    }
    match resolve(&kept.name) {
        Ok(now) if now.text() == kept.text() => None,
        Ok(_) => Some(format!(
            "policy {0} has changed since it was set on profile '{1}', which still has it as it was; to apply it: sv2 profile set {1} --policy {0}",
            kept.name, p.name
        )),
        Err(e) => Some(format!(
            "profile '{}' has policy {}, and the file no longer gives one ({}); the profile keeps it as it was set",
            p.name,
            kept.name,
            e.shown()
        )),
    }
}

// ---------------------------------------------------------------------------
// sv2 policy ...
// ---------------------------------------------------------------------------

/// The user's references that `r`'s file includes directly.
fn direct_includes(store: &Store, r: &Ref) -> Vec<String> {
    store
        .read(r)
        .ok()
        .flatten()
        .and_then(|t| policy::parse(&t).ok())
        .map(|items| {
            items
                .into_iter()
                .filter_map(|i| match i {
                    Item::Include { name, .. } => Some(name),
                    Item::Rule(_) => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the user's `from` includes `target`, directly or through others
/// of the user's, as the files say now.
fn includes(store: &Store, from: &Ref, target: &Ref) -> bool {
    if from.is_builtin() {
        return false;
    }
    let target = target.to_string();
    let mut seen = vec![from.to_string()];
    let mut queue = vec![from.clone()];
    while let Some(next) = queue.pop() {
        for inc in direct_includes(store, &next) {
            if inc == target {
                return true;
            }
            if let Some(r) = Ref::parse(&inc).filter(|r| !r.is_builtin()) {
                if !seen.contains(&inc) {
                    seen.push(inc);
                    queue.push(r);
                }
            }
        }
    }
    false
}

/// The user's policies and components that include `target` directly.
fn includers(store: &Store, target: &Ref) -> Vec<String> {
    let t = target.to_string();
    store
        .all_refs()
        .into_iter()
        .filter(|r| r != target && direct_includes(store, r).contains(&t))
        .map(|r| r.to_string())
        .collect()
}

/// The profiles, or nothing when the helper cannot be asked: what uses a
/// policy is then not known, which the caller says when it matters.
fn profiles_or_none() -> Option<Vec<ProfileLine>> {
    if crate::check_installed().is_err() {
        return Some(Vec::new());
    }
    list_profiles().ok()
}

/// The description of a built-in or a file: its first line,
/// `;; NAME: DESCRIPTION`. A unit test holds sv2's to what fits
/// `policy list` in 80 columns.
pub(crate) fn summary(name: &str, text: &str) -> String {
    text.lines()
        .next()
        .and_then(|l| l.strip_prefix(";; "))
        .and_then(|l| l.strip_prefix(name))
        .and_then(|l| l.strip_prefix(": "))
        .map(|d| d.trim_end_matches(['.', ',']).to_string())
        .unwrap_or_default()
}

/// What `sv2 policy list` shows: the policies, the components, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    All,
    Policies,
    Components,
}

impl Listed {
    /// The words of the command line, in the order of `from_word`.
    pub const WORDS: &'static [&'static str] = &["all", "policies", "components"];

    pub fn from_word(word: &str) -> Option<Listed> {
        match word {
            "all" => Some(Listed::All),
            "policies" => Some(Listed::Policies),
            "components" => Some(Listed::Components),
            _ => None,
        }
    }

    /// The tables it shows, in order: each a kind and its heading.
    fn tables(self) -> &'static [(Kind, &'static str)] {
        const POLICIES: (Kind, &str) = (Kind::Policy, "POLICY");
        const COMPONENTS: (Kind, &str) = (Kind::Component, "COMPONENT");
        match self {
            Listed::All => &[POLICIES, COMPONENTS],
            Listed::Policies => &[POLICIES],
            Listed::Components => &[COMPONENTS],
        }
    }
}

/// The tables of `policy list` for `what`, as text.
fn list_text(store: &Store, what: Listed) -> String {
    let tables: Vec<Vec<[String; 3]>> = what
        .tables()
        .iter()
        .map(|(kind, heading)| table(store, *kind, heading))
        .collect();
    format_list(&tables)
}

/// The references tab completion offers for `which`: sv2's, then the
/// user's. Only sv2's when the user's cannot be read (or are refused), and
/// nothing said: it is asked in the middle of a command line being typed.
pub fn names(which: crate::completions::Which) -> Vec<String> {
    use crate::completions::Which;
    let mut names: Vec<String> = BUILTINS
        .iter()
        .filter(|b| match which {
            Which::All => true,
            Which::Settable => !b.is_component(),
            Which::Yours => false,
        })
        .map(|b| b.reference.to_string())
        .collect();
    if let Ok(store) = Store::open() {
        let refs = match which {
            Which::Settable => store.refs(Kind::Policy),
            Which::All | Which::Yours => store.all_refs(),
        };
        names.extend(refs.iter().map(ToString::to_string));
        if which == Which::All {
            names.extend(store.definitions().iter().map(|(r, _, _)| r.to_string()));
        }
    }
    names
}

/// `sv2 policy list [all|policies|components]`.
pub fn list(what: Listed) -> ExitCode {
    let store = match Store::open() {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    print!("{}", list_text(&store, what));
    ExitCode::SUCCESS
}

/// One table of `policy list`: sv2's of one kind, then the user's.
fn table(store: &Store, kind: Kind, heading: &str) -> Vec<[String; 3]> {
    let mut rows = vec![[
        heading.to_string(),
        "FROM".to_string(),
        "DESCRIPTION".to_string(),
    ]];
    for b in BUILTINS.iter().filter(|b| b.kind == kind) {
        rows.push([
            b.reference.to_string(),
            "built-in".to_string(),
            summary(b.name, b.text),
        ]);
    }
    for r in store.refs(kind) {
        let text = store.read(&r).ok().flatten().unwrap_or_default();
        rows.push([r.to_string(), "yours".to_string(), summary(&r.name, &text)]);
    }
    if kind == Kind::Component {
        for (r, from, text) in store.definitions() {
            let about = summary(&r.name, &text);
            rows.push([r.to_string(), from.label().to_string(), about]);
        }
    }
    rows
}

/// The tables of `policy list`, with a blank line between one and the next.
fn format_list(tables: &[Vec<[String; 3]>]) -> String {
    let format = |rows: &Vec<[String; 3]>| {
        let width = |col: usize| rows.iter().map(|r| r[col].len()).max().unwrap_or(0);
        let (w0, w1) = (width(0), width(1));
        rows.iter()
            .map(|r| {
                let line = format!("{:<w0$}  {:<w1$}  {}", r[0], r[1], r[2]);
                format!("{}\n", line.trim_end())
            })
            .collect::<String>()
    };
    tables.iter().map(format).collect::<Vec<_>>().join("\n")
}

/// The paths a policy is filled in with for one of this user's profiles,
/// and its account's UID: none before `sv2 profile add` has made the
/// account (policy::UID_STAND_IN is filled in).
fn vars_for(profile: &str) -> Result<Vars, Error> {
    let me = crate::accounts::by_uid(crate::accounts::uid())
        .ok_or_else(|| Error::new("who am I?", Obelus("verbose mongoose")))?;
    let user = me.name.to_string_lossy().into_owned();
    let account = account_name(&user, profile);
    Ok(Vars {
        workspace_root: WORKSPACE_ROOT.to_string(),
        workspace_user_dir: workspace_user_dir(&user),
        workspace: workspace_path(&user, profile),
        home: home_path(&account),
        uid: crate::accounts::by_name(&account).map(|a| a.uid),
    })
}

/// What the helper would render for `items` as the user's default
/// profile's policy. A component is rendered alone, as if it were one.
fn render_for_user(r: &Ref, items: &[Item]) -> Result<String, Error> {
    let kept = Kept {
        name: render_name(r),
        items: items.to_vec(),
    };
    policy::render(&kept, &vars_for(sv2_common::DEFAULT_PROFILE)?, &[])
}

/// What `policy show --expanded` prints: the profile the helper would render
/// for `placed` (the items of `r`, `placed_of`), with a `;; from NAME` line
/// before each run of rules that one of the user's includes brings, at any
/// depth. The rules written in `r` itself have none. Only what is shown has
/// the labels: the helper is sent the items, and renders them without.
fn expanded_text(r: &Ref, placed: &[Placed], vars: &Vars) -> Result<String, Error> {
    let kept = Kept {
        name: render_name(r),
        items: items(placed),
    };
    let me = r.to_string();
    let mut from: Option<&str> = None;
    let mut out = String::new();
    for part in policy::parts(&kept, vars, &[])? {
        let Some(p) = part.item.and_then(|i| placed.get(i)) else {
            from = None;
            out.push_str(&part.text);
            continue;
        };
        if from != Some(p.policy.as_str()) {
            from = Some(&p.policy);
            if p.policy != me {
                // After the empty line an include starts with, if it has one.
                let text = part.text.strip_prefix('\n').unwrap_or(&part.text);
                out.push_str(&format!("\n;; from {}\n{text}", p.policy));
                continue;
            }
        }
        out.push_str(&part.text);
    }
    Ok(out)
}

/// `sv2 policy show NAME [--expanded]`.
pub fn show(reference: &str, expanded: bool) -> ExitCode {
    let result = (|| -> Result<(), Error> {
        let r = parse_ref(reference)?;
        let store = Store::open()?;
        if expanded {
            let vars = vars_for(sv2_common::DEFAULT_PROFILE)?;
            let placed = placed_of(&store, &r)?;
            let text = expanded_text(&r, &placed, &vars)?;
            print!("{text}");
            let mut block = Block::new("Show policy", r.to_string())
                .note("(expanded)")
                .field(
                    "as for",
                    Value::new()
                        .plain("profile ")
                        .name(sv2_common::DEFAULT_PROFILE),
                );
            let items: Vec<Item> = placed.iter().map(|p| p.item.clone()).collect();
            // As the helper renders it: the SSH ports are closed unless the
            // policy has a mark that opens them.
            let login = Kept {
                name: render_name(&r),
                items: items.clone(),
            }
            .ssh_login();
            if login == policy::SshLogin::Refused {
                block.push(
                    "also",
                    "the helper closes every SSH port this Mac's sshd has",
                );
            } else {
                block.push("also", "the helper leaves this Mac's SSH ports open");
                block.more("also", format!("sshd: login {}", login.about()));
            }
            if vars.uid.is_none() && policy::uses_uid(&items) {
                block.push(
                    "uid",
                    Value::new()
                        .plain(policy::UID_STAND_IN)
                        .plain(" stands in: the profile has no account yet"),
                );
                block.more(
                    "uid",
                    Value::new()
                        .command(format!("sv2 profile add {}", sv2_common::DEFAULT_PROFILE))
                        .plain(" fills in the account's"),
                );
            }
            crate::said::say(&block);
            say_caveats(&store, &r)?;
            return Ok(());
        }
        let text = if r.is_builtin() {
            builtin(reference)
                .map(|b| b.text.to_string())
                .ok_or_else(|| not_found(&r, Obelus("lanky wombat")))?
        } else {
            store
                .read(&r)?
                .ok_or_else(|| not_found(&r, Obelus("fastidious gherkin")))?
        };
        print!("{text}");
        say_caveats(&store, &r)
    })();
    result.map_or_else(|e| fail(&e), |()| ExitCode::SUCCESS)
}

/// For `policy show`: the caveats of `r` with its includes', on standard
/// error, whatever `--no-policy-warnings` says: they were asked for.
fn say_caveats(store: &Store, r: &Ref) -> Result<(), Error> {
    let caveats = store.caveats(r)?;
    if let Some(b) = caveats_block(&r.to_string(), &caveats, "(printed by profile add|set)") {
        crate::said::say(&b);
    }
    Ok(())
}

/// `sandbox-exec` loads a profile in well under a second.
const LOAD_LIMIT: Duration = Duration::from_secs(10);

/// What `check_items` loads for `r`: a policy's items; a component's after
/// an include of sv2/default, as a profile uses it. A component alone
/// allows no process-exec, so sandbox-exec could not start the command it
/// runs under the profile it loads.
fn checked_items(r: &Ref, items: &[Item]) -> Vec<Item> {
    if !r.is_component() {
        return items.to_vec();
    }
    let mut all = vec![Item::Include {
        name: DEFAULT_POLICY.to_string(),
        line: 0,
    }];
    all.extend_from_slice(items);
    all
}

/// Render `items` (`checked_items`) for this user's default profile, and
/// load it under `sandbox-exec` as this user, as the helper will.
fn check_items(r: &Ref, items: &[Item]) -> Result<(), Error> {
    let text = render_for_user(r, &checked_items(r, items))?;
    let what = if r.is_component() {
        format!("{DEFAULT_POLICY} with {r} in it")
    } else {
        r.to_string()
    };
    let scratch = tempdir("sv2-policy-check")?;
    let path = scratch.join("profile.sb");
    let result = (|| {
        std::fs::write(&path, &text).map_err(|e| {
            Error::new(
                format!("{}: {e}", path.display()),
                Obelus("petulant puffin"),
            )
        })?;
        load(&path, &what)
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

/// Load the profile at `path` under sandbox-exec; `what` names it. It is
/// given the tag parameter, without which a rendered profile does not
/// load, as the helper gives it: for this user's default profile (which
/// `render_for_user` renders for), with the session ID of a load test.
fn load(path: &Path, what: &str) -> Result<(), Error> {
    let me = crate::accounts::by_uid(crate::accounts::uid())
        .ok_or_else(|| Error::new("who am I?", Obelus("bewildered sundial")))?;
    let user = me.name.to_string_lossy().into_owned();
    let mut child = Command::new("/usr/bin/sandbox-exec")
        .args(tag_params(&user, DEFAULT_PROFILE, LOAD_TEST_SESSION_ID))
        .arg("-f")
        .arg(path)
        .arg("/usr/bin/true")
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            Error::new(
                format!("cannot run sandbox-exec: {e}"),
                Obelus("plucky flamingo"),
            )
        })?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = e.read_to_string(&mut err);
                }
                return if status.success() {
                    Ok(())
                } else {
                    Err(Error::new(
                        format!("sandbox-exec does not load {what}: {}", err.trim()),
                        Obelus("hopeful cuttlefish"),
                    ))
                };
            }
            Ok(None) if start.elapsed() < LOAD_LIMIT => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::new(
                    format!(
                        "sandbox-exec did not load {what} within {} seconds",
                        LOAD_LIMIT.as_secs()
                    ),
                    Obelus("dawdling albatross"),
                ));
            }
            Err(e) => {
                return Err(Error::new(
                    format!("cannot wait for sandbox-exec: {e}"),
                    Obelus("mirthful pancake"),
                ))
            }
        }
    }
}

/// A new directory of this user's own, in its temporary directory.
fn tempdir(prefix: &str) -> Result<PathBuf, Error> {
    let base = std::env::temp_dir();
    for n in 0..100u32 {
        let dir = base.join(format!("{prefix}.{}.{n}", std::process::id()));
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(Error::new(
                    format!("{}: {e}", dir.display()),
                    Obelus("gallant bumblebee"),
                ))
            }
        }
    }
    Err(Error::new(
        format!("cannot make a directory in {}", base.display()),
        Obelus("nonchalant unicycle"),
    ))
}

/// `sv2 policy check NAME`: a policy or a component. Parse it, replace the
/// includes of yours, load it under sandbox-exec (a component inside
/// sv2/default, `checked_items`), and read it for rules that do nothing
/// (`validated`), as for the default profile.
pub fn check(reference: &str) -> ExitCode {
    let result = (|| -> Result<(), Error> {
        let r = parse_ref(reference)?;
        let placed = placed_of(&Store::open()?, &r)?;
        check_items(&r, &items(&placed))?;
        validated(&r, &placed, sv2_common::DEFAULT_PROFILE)
    })();
    match result {
        Ok(()) => {
            crate::said::say(
                &Block::new("Check policy", reference).field("result", "parses and loads"),
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

/// Refuse a built-in where only the user's own will do, and the rules of a
/// definition, which are a file of the definition.
fn refuse_builtin(r: &Ref, verb: &str) -> Result<(), Error> {
    if r.is_definition() {
        return Err(Error::new(format!("{r} is the [sandbox] rules of a definition and cannot be {verb} here; change the file in the definition's directory instead"), Obelus("peckish heron")));
    }
    if !r.is_builtin() {
        return Ok(());
    }
    if r.is_component() {
        Err(Error::new(format!("{r} is built in and cannot be {verb}; a policy or component of yours can include it, and add rules after it: (include \"{r}\")"), Obelus("doleful flagon")))
    } else {
        Err(Error::new(format!("{r} is built in and cannot be {verb}; to start a policy of your own from it: sv2 policy new NAME --from {r}"), Obelus("sleepy cormorant")))
    }
}

/// `sv2 policy edit NAME`: as `visudo`. The editor gets a copy, the copy is
/// checked, and only a copy that passes replaces the file. No profile
/// changes: the `profile set` command is printed for each that has it, or a
/// policy that includes it.
pub fn edit(reference: &str) -> ExitCode {
    match edit_inner(reference) {
        Ok(code) => code,
        Err(e) => fail(&e),
    }
}

fn edit_inner(reference: &str) -> Result<ExitCode, Error> {
    let r = parse_ref(reference)?;
    refuse_builtin(&r, "edited")?;
    let store = Store::open()?;
    let original = store.read(&r)?.ok_or_else(|| {
        not_found(&r, Obelus("testy platypus"))
            .context(|m| format!("{m}; to write it: sv2 policy new {r}"))
    })?;
    let file = store
        .path(&r)
        .ok_or_else(|| not_found(&r, Obelus("wobbly cabbage")))?;
    let dir = file
        .parent()
        .ok_or_else(|| Error::new("a file with no directory", Obelus("frazzled barnacle")))?
        .to_path_buf();
    let copy = dir.join(format!(".{}.sb.edit-{}", r.name, std::process::id()));
    write_new(&copy, &original)?;
    let result = (|| -> Result<ExitCode, Error> {
        loop {
            run_editor(&copy)?;
            let text = std::fs::read_to_string(&copy).map_err(|e| {
                Error::new(format!("{}: {e}", copy.display()), Obelus("jovial muffin"))
            })?;
            if text == original {
                crate::said::say(
                    &Block::new("Change policy", r.to_string()).field("changed", "nothing"),
                );
                return Ok(ExitCode::SUCCESS);
            }
            let checked = if text.len() > MAX_POLICY_BYTES {
                Err(Error::new(
                    format!("a policy may be at most {} KiB", MAX_POLICY_BYTES / 1024),
                    Obelus("verbose sprocket"),
                ))
            } else {
                store.expand_placed(&r, Some(&text)).and_then(|placed| {
                    check_items(&r, &items(&placed))?;
                    validated(&r, &placed, sv2_common::DEFAULT_PROFILE)
                })
            };
            match checked {
                Ok(()) => {
                    std::fs::rename(&copy, &file).map_err(|e| {
                        Error::new(
                            format!(
                                "cannot replace {} with the edited copy: {e}.",
                                file.display()
                            ),
                            Obelus("quizzical marmot"),
                        )
                    })?;
                    let mut b = Block::new("Change policy", r.to_string())
                        .field("saved", Value::new().path(file.display().to_string()));
                    set_commands(&store, &r, &mut b);
                    crate::said::say(&b);
                    return Ok(ExitCode::SUCCESS);
                }
                Err(e) => {
                    crate::error(&e.context(|m| format!("the edited copy was not saved: {m}")));
                    let interactive =
                        std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
                    if !(interactive && ask("Edit it again? [y/N] ")) {
                        crate::said::say(
                            &Block::new("Change policy", r.to_string()).field("changed", "nothing"),
                        );
                        return Ok(ExitCode::FAILURE);
                    }
                }
            }
        }
    })();
    let _ = std::fs::remove_file(&copy);
    result
}

/// Create `path` with `text`; it must not exist.
fn write_new(path: &Path, text: &str) -> Result<(), Error> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|e| {
            Error::new(
                format!("{}: {e}", path.display()),
                Obelus("doleful figurine"),
            )
        })?;
    f.write_all(text.as_bytes())
        .map_err(|e| Error::new(format!("{}: {e}", path.display()), Obelus("stoic radish")))
}

/// `$VISUAL`, then `$EDITOR`, then vi, on `path`. Words in the variable are
/// split by the shell, as other tools do.
fn run_editor(path: &Path) -> Result<(), Error> {
    let status = Command::new("/bin/sh")
        .args(["-c", "exec ${VISUAL:-${EDITOR:-vi}} \"$1\"", "sh"])
        .arg(path)
        .status()
        .map_err(|e| {
            Error::new(
                format!("cannot run an editor: {e}"),
                Obelus("meandering chinchilla"),
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::new(
            format!("the editor did not finish well ({status}); nothing was saved"),
            Obelus("blustery hourglass"),
        ))
    }
}

/// Fields of `block` for a changed file: that no profile has changed, and
/// the command that applies it to each profile whose policy is it or
/// includes it.
fn set_commands(store: &Store, changed: &Ref, block: &mut Block) {
    block.push("profiles", "none changed");
    let Some(profiles) = profiles_or_none() else {
        block.push(
            "apply",
            Value::new().command("sv2 profile set PROFILE --policy=POLICY"),
        );
        return;
    };
    for p in &profiles {
        let Ok(kept) = kept_for(p) else { continue };
        let Some(has) = Ref::parse(&kept.name) else {
            continue;
        };
        if has == *changed || includes(store, &has, changed) {
            block.more(
                "apply",
                Value::new().command(format!("sv2 profile set {} --policy={}", p.name, kept.name)),
            );
        }
    }
}

/// Why `r` cannot be removed or renamed: what uses it.
fn in_use(store: &Store, r: &Ref) -> Result<(), Error> {
    let profiles = profiles_or_none().ok_or_else(|| {
        Error::new(
            format!("cannot tell which profiles use {r}, so it is left as it is"),
            Obelus("jaunty pangolin"),
        )
    })?;
    let profiles: Vec<String> = profiles
        .iter()
        .filter(|p| {
            kept_for(p)
                .ok()
                .and_then(|k| Ref::parse(&k.name))
                .is_some_and(|has| has == *r || includes(store, &has, r))
        })
        .map(|p| p.name.clone())
        .collect();
    let others = includers(store, r);
    if profiles.is_empty() && others.is_empty() {
        return Ok(());
    }
    let mut what = Vec::new();
    if !profiles.is_empty() {
        what.push(format!(
            "profile{} {} ha{} it",
            if profiles.len() == 1 { "" } else { "s" },
            profiles.join(", "),
            if profiles.len() == 1 { "s" } else { "ve" }
        ));
    }
    if !others.is_empty() {
        what.push(format!(
            "{} include{} it",
            others.join(", "),
            if others.len() == 1 { "s" } else { "" }
        ));
    }
    Err(Error::new(
        format!(
            "{r} is in use: {}. Change {} first.",
            what.join("; and "),
            if profiles.is_empty() {
                "what includes it"
            } else {
                "those profiles' policies"
            }
        ),
        Obelus("wistful cuttlefish"),
    ))
}

/// `sv2 policy rename OLD NEW`: yours, and to the same kind.
pub fn rename(old: &str, new: &str) -> ExitCode {
    let result = (|| -> Result<(), Error> {
        let (from, to) = (parse_ref(old)?, parse_ref(new)?);
        refuse_builtin(&from, "renamed")?;
        if to.is_definition() {
            refuse_builtin(&to, "written")?;
        }
        if to.is_builtin() {
            return Err(Error::new(
                format!("{to} is a name sv2 keeps for its own"),
                Obelus("lackadaisical saxophone"),
            ));
        }
        if from.kind != to.kind {
            return Err(Error::new(format!("{from} and {to} are not the same kind: a rename keeps a policy a policy and a component a component"), Obelus("giddy periscope")));
        }
        let store = Store::open()?;
        if store.read(&from)?.is_none() {
            return Err(not_found(&from, Obelus("indignant cabbage")));
        }
        in_use(&store, &from)?;
        let (src, dst) = (
            store
                .path(&from)
                .ok_or_else(|| not_found(&from, Obelus("bewildered lighthouse")))?,
            store
                .path(&to)
                .ok_or_else(|| not_found(&to, Obelus("wistful quokka")))?,
        );
        // link refuses a name that exists, so nothing is overwritten.
        std::fs::hard_link(&src, &dst).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => Error::new(
                format!("there is a {to} already"),
                Obelus("sneezy pocketwatch"),
            ),
            _ => Error::new(
                format!("cannot rename {}: {e}.", src.display()),
                Obelus("wandering lectern"),
            ),
        })?;
        std::fs::remove_file(&src).map_err(|e| {
            Error::new(
                format!("{}: {e}", src.display()),
                Obelus("harried lighthouse"),
            )
        })?;
        crate::said::say(
            &Block::new("Rename policy", from.to_string())
                .field("now", Value::new().name(to.to_string())),
        );
        Ok(())
    })();
    result.map_or_else(|e| fail(&e), |()| ExitCode::SUCCESS)
}

/// `sv2 policy remove NAME`: yours, and not while in use.
pub fn remove(reference: &str) -> ExitCode {
    let result = (|| -> Result<(), Error> {
        let r = parse_ref(reference)?;
        refuse_builtin(&r, "removed")?;
        let store = Store::open()?;
        if store.read(&r)?.is_none() {
            return Err(not_found(&r, Obelus("giddy pelican")));
        }
        in_use(&store, &r)?;
        let path = store
            .path(&r)
            .ok_or_else(|| not_found(&r, Obelus("wary crankshaft")))?;
        std::fs::remove_file(&path).map_err(|e| {
            Error::new(format!("{}: {e}", path.display()), Obelus("twitchy gazebo"))
        })?;
        crate::said::say(&Block::new("Remove policy", r.to_string()));
        Ok(())
    })();
    result.map_or_else(|e| fail(&e), |()| ExitCode::SUCCESS)
}

// ---------------------------------------------------------------------------
// sv2 policy new
// ---------------------------------------------------------------------------

/// What `policy new NAME` writes without `--from`: `sv2/default`, with a
/// comment on each line and examples of what can follow.
const POLICY_TEMPLATE: &str = r#";; NAME: a policy of your own
;;
;; A policy holds three forms, and later rules win over earlier ones of the
;; same operation (https://sandvault.codeofhonor.com/docs/sv2/policies/):
;;   (include "POLICY-OR-COMPONENT")   its rules, here
;;   (allow OPERATION... FILTER...)
;;   (deny OPERATION... FILTER...)
;; sv2's are sv2/NAME and sv2/component/NAME; yours are NAME and
;; component/NAME; agent/NAME and browser/NAME are the rules a definition
;; brings. See them all with: sv2 policy list
;; A path is absolute, or starts with $HOME or $WORKSPACE (the sandbox's).
;; $UID in a path is the UID of the sandbox's account.
;;
;; Check it with: sv2 policy check NAME
;; Give it to a profile with: sv2 profile set PROFILE --policy NAME

;; Everything a profile has by default; see: sv2 policy show sv2/default
(include "sv2/default")

;; For example, let the sandbox read a directory of yours:
;; (allow file-read* (subpath "/Users/you/reference"))
;;
;; Or keep it from writing somewhere in its workspace:
;; (deny file-write* (subpath "$WORKSPACE/vendor"))
"#;

/// What `policy new component/NAME` writes: nothing but comments.
const COMPONENT_TEMPLATE: &str = r#";; NAME: a component of your own
;;
;; A component is a piece of a policy: a policy includes it with
;; (include "component/NAME"), where its rules are to go. It is not a
;; policy alone, and no profile is given it. The forms are a policy's:
;; include, allow and deny (https://sandvault.codeofhonor.com/docs/sv2/policies/).
;;
;; Check it with: sv2 policy check component/NAME

;; For example, let the sandbox read a directory of yours:
;; (allow file-read* (subpath "/Users/you/reference"))
"#;

/// The text `policy new` writes. `from` is a policy, written as an include
/// so that it is followed and not copied.
fn new_text(r: &Ref, from: Option<&Ref>) -> String {
    match from {
        Some(from) => format!(
            ";; {name}: made from {from}\n\
             ;;\n\
             ;; By sv2 policy new, as an include, so that {from} is followed\n\
             ;; and not copied. Check it with: sv2 policy check {name}\n\
             (include \"{from}\")\n",
            name = r.name
        ),
        None if r.is_component() => COMPONENT_TEMPLATE
            .replace("component/NAME", &r.to_string())
            .replace("NAME", &r.name),
        None => POLICY_TEMPLATE.replace("NAME", &r.name),
    }
}

/// `sv2 policy new NAME [--from POLICY]`: NAME is `NAME` for a policy or
/// `component/NAME` for a component; `--from` only for a policy, from a
/// policy.
pub fn new(reference: &str, from: Option<&str>) -> ExitCode {
    let result = (|| -> Result<PathBuf, Error> {
        let r = parse_ref(reference)?;
        if r.is_definition() {
            refuse_builtin(&r, "written")?;
        }
        if r.is_builtin() {
            return Err(Error::new(
                format!(
                    "{r} is a name sv2 keeps for its own; yours have no sv2/: {}",
                    if r.is_component() {
                        format!("component/{}", r.name)
                    } else {
                        r.name.clone()
                    }
                ),
                Obelus("squeamish flugelhorn"),
            ));
        }
        let mut store = Store::open()?;
        let from = match from {
            None => None,
            Some(_) if r.is_component() => {
                return Err(Error::new(
                    "--from makes a policy from a policy; a component starts from the template",
                    Obelus("contrite lozenge"),
                ))
            }
            Some(f) => {
                let f = policy::check_settable(f)?;
                // It must be there, as a file of yours or one of sv2's.
                items_of(&store, &f)?;
                Some(f)
            }
        };
        store.ensure_dir(r.kind)?;
        if store.read(&r)?.is_some() {
            return Err(Error::new(format!("there is a {r} already; to change it: sv2 policy edit {r}, or if sv2 policy new made it: sv2 policy new {r} --again"), Obelus("reclusive griffin")));
        }
        // The questions, on a terminal, for a policy from sv2/default;
        // without one, the template, asking nothing.
        let text = if from.is_none() && !r.is_component() && interactive() {
            let answers = ask_on_terminal(&r.name, &wizard::Answers::default())?;
            wizard::render(&r.name, &answers, default_text())?
        } else {
            new_text(&r, from.as_ref())
        };
        // What is written parses, expands, loads and has no rule that does
        // nothing, or is not written.
        let placed = store.expand_placed(&r, Some(&text))?;
        if !r.is_component() {
            check_items(&r, &items(&placed))?;
        }
        validated(&r, &placed, sv2_common::DEFAULT_PROFILE)?;
        let path = store
            .path(&r)
            .ok_or_else(|| Error::new("the directory vanished", Obelus("meandering albatross")))?;
        write_new(&path, &text).map_err(|e| {
            if path.exists() {
                Error::new(
                    format!("there is a {r} already"),
                    Obelus("squeamish snorkel"),
                )
            } else {
                e
            }
        })?;
        Ok(path)
    })();
    match result {
        Ok(path) => {
            println!("{}", path.display());
            let edit = Value::new().command(format!("sv2 policy edit {reference}"));
            let b = if reference.starts_with("component/") {
                Block::new("Add component", reference)
                    .field("edit", edit)
                    .field(
                        "include",
                        Value::new()
                            .command(format!("(include \"{reference}\")"))
                            .plain(" in a policy"),
                    )
            } else {
                Block::new("Add policy", reference)
                    .field("edit", edit)
                    .field(
                        "apply",
                        Value::new()
                            .command(format!("sv2 profile set PROFILE --policy={reference}")),
                    )
            };
            crate::said::say(&b);
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// sv2/default's text, with its markers.
fn default_text() -> &'static str {
    builtin(DEFAULT_POLICY).map_or("", |b| b.text)
}

fn ask_on_terminal(name: &str, now: &wizard::Answers) -> Result<wizard::Answers, Error> {
    wizard::ask(name, now, crate::passwd_home().as_deref())
}

/// `sv2 policy new NAME --again`: the file the wizard wrote, written again
/// from sv2/default as it is now and the answers recorded in it (asked
/// again on a terminal, with those as what return keeps).
pub fn new_again(reference: &str) -> ExitCode {
    let result = (|| -> Result<bool, Error> {
        let r = parse_ref(reference)?;
        if r.is_builtin() || r.is_component() {
            return Err(Error::new(format!("--again makes again a policy of yours that sv2 policy new made; {r} is not one"), Obelus("flustered earwig")));
        }
        let store = Store::open()?;
        let old = store
            .read(&r)?
            .ok_or_else(|| not_found(&r, Obelus("blustery earwig")))?;
        let answers = match wizard::read_back(&old)? {
            wizard::Made::NotMade => {
                return Err(Error::new(format!("{r} was not made by sv2 policy new (it records no answers); edit it with: sv2 policy edit {r}"), Obelus("jittery foghorn")))
            }
            wizard::Made::Answers { untouched: false, .. } => {
                return Err(Error::new(format!("{r} was edited by hand after sv2 policy new made it, and --again would undo that; keep editing it with: sv2 policy edit {r}"), Obelus("sassy pelican")))
            }
            wizard::Made::Answers { answers, .. } => answers,
        };
        let answers = if interactive() {
            ask_on_terminal(&r.name, &answers)?
        } else {
            answers
        };
        let text = wizard::render(&r.name, &answers, default_text())?;
        if text == old {
            crate::said::say(&Block::new("Make policy again", r.to_string()).field(
                "changed",
                Value::new().plain("nothing ").dim(format!(
                    "(it is what {DEFAULT_POLICY} and its answers make)"
                )),
            ));
            return Ok(false);
        }
        let placed = store.expand_placed(&r, Some(&text))?;
        check_items(&r, &items(&placed))?;
        validated(&r, &placed, sv2_common::DEFAULT_PROFILE)?;
        let file = store
            .path(&r)
            .ok_or_else(|| not_found(&r, Obelus("woebegone jackdaw")))?;
        let dir = file
            .parent()
            .ok_or_else(|| Error::new("a file with no directory", Obelus("forlorn parsnip")))?;
        let copy = dir.join(format!(".{}.sb.again-{}", r.name, std::process::id()));
        write_new(&copy, &text)?;
        std::fs::rename(&copy, &file).map_err(|e| {
            let _ = std::fs::remove_file(&copy);
            Error::new(
                format!("cannot replace {} with the new text: {e}.", file.display()),
                Obelus("rumpled quartermaster"),
            )
        })?;
        let mut b = Block::new("Make policy again", r.to_string())
            .field("saved", Value::new().path(file.display().to_string()));
        set_commands(&store, &r, &mut b);
        crate::said::say(&b);
        Ok(true)
    })();
    result.map_or_else(|e| fail(&e), |_| ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests;
