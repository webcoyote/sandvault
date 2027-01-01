# sv2 errors and warnings

Every error and warning of sv2 and sv2-helper ends with an obelus,
two words in brackets that name the one place in the code that found
the problem ([OBELUS.md](OBELUS.md)). This list is made by
`scripts/list-obelus`; do not edit it by hand.

In a message, «name» is filled in when it is shown, and «…» is a value
given by position, often the operating system's own error. A message
may be shown with more around it ("…; going on without it"); its
obelus stays the one of the place that found the problem.

793 obelus.

| Obelus | Kind | Message | Where |
|---|---|---|---|
| absent scrivener | error | cannot record this session's denials: «e» | `cli/src/audit/recorder.rs` `started` |
| absent stagecoach | usage error | a session ID, as sv2 audit lists them | `cli/src/args.rs` `parse_audit` |
| absentminded postcard | warning | cannot write in «…»: «e» | `cli/src/repos.rs` `remember` |
| amiable doorknob | warning | macOS will stop «name» as it starts ("Killed: 9"): Homebrew downloaded «…» and Apple has not notarized it. If you trust it, approve it yourself: xattr -d com.apple.quarantine '«…»' | `cli/src/main.rs` `ensure_installed` |
| amiable hedgehog | error | brew must name one formula or one cask | `cli/src/browser.rs` `parse` |
| amiable rutabaga | error | «…» failed («…»): «…» | `helper/src/ds.rs` `try_write` |
| backstage understudy | error | git runs «HELPER_NAME» itself, for an address sv2::PROFILE/NAME | `cli/src/repo.rs` `remote_helper` |
| baffled cartographer | error | the test denial is in the system log, and sv2 audit does not understand the log format | `cli/src/audit/show.rs` `self_test` |
| bashful bobbin | error | a group named «ALLOWED_GROUP» already exists ('«real»') and was not created by sv2; refusing to use it. | `helper/src/ops.rs` `ensure_allowed_group` |
| bashful cormorant | error | told must be plain text, on one line | `cli/src/browser.rs` `parse` |
| bashful crankshaft | error | cannot run «program»: «e» | `helper/src/sys.rs` `run` |
| bashful gumdrop | error | gh in the sandbox is not logged in | `cli/src/credentials.rs` `gh_token` |
| bashful harmonium | usage error | --classic is for login, which must be typed: sv2 github token login --classic | `cli/src/args.rs` `parse_gh_token` |
| bashful harpsichord | error | cannot run sandbox-exec: «e» | `cli/src/audit/recorder.rs` `probe` |
| bashful ledger | error | not a session ID: «session» | `cli/src/audit/store.rs` `file` |
| bashful marionette | error | no profile named '«name»'; create it with: sv2 profile add «name» | `cli/src/main.rs` `profile_show` |
| bashful pretzel | error | cannot create «…»: «e» | `cli/src/report.rs` `open` |
| bashful scallop | error | there is no such policy | `common/src/policy.rs` `expand_one` |
| bashful sextant | error | dup: «…» | `helper/src/sys.rs` `names_in` |
| bashful thimble | error | «ACCEPT_KEY» names what it accepts: «…» | `common/src/policy.rs` `accepts` |
| befuddled accordion | usage error | no completions for the shell '«word»': there are «…» | `cli/src/args.rs` `parse_completions` |
| befuddled camshaft | error | cannot run «program»: «e» | `helper/src/sys.rs` `run_command_timed` |
| befuddled cobbler | error | «path» is not a root-owned, protected directory | `cli/src/repair.rs` `open_workspace` |
| befuddled lighthouse | usage error | sv2 github: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse` |
| befuddled narwhal | error | cannot find your home directory | `cli/src/agent.rs` `create` |
| befuddled thimble | error | cannot stat: «e» | `cli/src/repair.rs` `take_ownership` |
| bemused stethoscope | usage error | unknown option '«w»' | `cli/src/args.rs` `parse_audit` |
| bewildered compass | error | sv2 cannot tell which directory it was started in. Because «who» --write-scope=project sv2 must start in the workspace of profile '«profile»': cd into a directory of the workspace and run sv2 again, or add --write-scope=workspace to write the whole workspace | `cli/src/shell.rs` `start` |
| bewildered croquet | error | /usr/bin/find did not end cleanly: «e» | `cli/src/migrate.rs` `foreign_directories` |
| bewildered earwig | error | the sandbox's clipboard holds U+«…» on line «line», a character a terminal acts on or that changes how text reads; your clipboard was not changed. To see it in the sandbox: pbpaste \| cat -v | `cli/src/clipboard.rs` `check_copied` |
| bewildered lighthouse | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `rename` |
| bewildered mandolin | error | cannot clear set-group-ID bit: «…» | `cli/src/repair.rs` `take_group` |
| bewildered omelette | error | shell is part of sv2 and has no definition | `cli/src/main.rs` `agent_new` |
| bewildered periscope | error | --ios is gone: the iOS simulator now comes with a profile's policy, in every session of the profile. To give profile '«profile»' the simulator, run: sv2 profile set «profile» --policy «DEFAULT_IOS_POLICY» | `cli/src/main.rs` `ios_option_gone` |
| bewildered platypus | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `placed_of` |
| bewildered postmark | usage error | sv2 repo: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_repo` |
| bewildered rutabaga | error | the sandbox file of profile '«profile»' does not say which policy it has; run: sv2 profile add «profile» | `helper/src/ops.rs` `policy_matches` |
| bewildered signpost | usage error | `sv2 «old»` is now `sv2 «new»`; the old name goes away in a later release | `cli/src/args.rs` `take_moved` |
| bewildered sundial | error | who am I? | `cli/src/policies.rs` `load` |
| bewildered teapot | error | cannot ask GitHub what the token's scopes are: «e» | `cli/src/credentials.rs` `classic_scopes` |
| bilingual scarecrow | usage error | sv2 audit suggest prints rules to copy into a policy, not JSON: give it without --json (sv2 audit --session ID --json has the denials) | `cli/src/args.rs` `parse_audit` |
| blank canvas | error | this git repository has no commit yet, so there is nothing to give the sandbox: commit something, then run sv2 again | `cli/src/sync.rs` `find` |
| blank telegram | error | no record of session «id» and no tagged denial of it in the last day, so there is nothing to write | `cli/src/audit/show.rs` `session` |
| blithe bagpipe | error | grants must be a short line of plain text | `cli/src/agent.rs` `parse` |
| blithe metronome | error | «file»: «e» | `cli/src/agent.rs` `read_script` |
| blithe pretzel | error | «ws_path» does not belong to you | `cli/src/repair.rs` `open_workspace` |
| blithe saxophone | error | a filter starts with its name, such as subpath | `common/src/policy.rs` `filter` |
| blustery dormouse | usage error | «a» needs a profile name | `cli/src/args.rs` `take_profile` |
| blustery earwig | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `new_again` |
| blustery hourglass | error | the editor did not finish well («status»); nothing was saved | `cli/src/policies.rs` `run_editor` |
| blustery pancake | error | the «SANDBOX_GROUP» group is missing or was not created by sv2; an admin must run: sv2 install | `helper/src/ops.rs` `join_sandbox_group` |
| borrowed periscope | error | «…» holds the denials of a session of «…», not of yours; replay them as that user | `cli/src/policies/replay.rs` `check_replay` |
| bottomless puddle | error | cannot use the current directory: «e» | `cli/src/main.rs` `repo_command` |
| brazen periwinkle | error | profile '«profile»' holds a classic token («scopes»), stored with sv2 github token login --classic; it reaches every repository you can reach | `cli/src/credentials.rs` `classic_warning` |
| brusque harmonica | usage error | unexpected '«v»' after the topic | `cli/src/args.rs` `parse_help` |
| bumbling blunderbuss | error | include takes a policy or component in quotes | `common/src/policy.rs` `form` |
| bumbling caravel | error | cannot run «…»: «e» | `cli/src/migrate.rs` `stop_v1` |
| bumbling cassowary | error | create «tmp»: «e» | `helper/src/sys.rs` `write_atomic` |
| bumbling marionette | error | «…»: «e» | `cli/src/migrate.rs` `migrate` |
| bumbling teacup | error | «…»: «e» | `cli/src/home.rs` `walk` |
| bumbling ukulele | error | cannot clear set-ID bits: «…» | `cli/src/repair.rs` `clear_set_id` |
| butterfingered courier | error | your uncommitted changes were not sent to the sandbox: «why» | `cli/src/sync.rs` `uncommitted` |
| capricious anvil | error | create «HELPER_DIR»: «e» | `helper/src/ops.rs` `install_helper_binary` |
| capricious cabbage | error | run sv2 as yourself, not as root | `helper/src/main.rs` `caller_from_sudo` |
| capricious chinchilla | error | could not drop privileges to UID «uid» | `helper/src/sys.rs` `kill_all_processes_of` |
| capricious doorknob | error | the value of «name» must be plain text | `cli/src/agent.rs` `parse` |
| capricious lozenge | usage error | invalid profile name '«profile»': use 1-16 characters from a-z and 0-9 | `cli/src/args.rs` `parse_run` |
| capricious spatula | error | bypass_flag '«flag»' is not a long option | `cli/src/agent.rs` `parse` |
| capricious wheelbarrow | error | «…»: «e» | `cli/src/agent.rs` `create` |
| cautious pallbearer | error | the work in '«name»' was not saved, so nothing was removed | `cli/src/repos.rs` `save` |
| cheeky basilisk | error | registry line «lineno»: id out of range | `helper/src/registry.rs` `parse` |
| cheeky croquet | error | the sandbox's clipboard is not UTF-8 text; your clipboard was not changed | `cli/src/clipboard.rs` `check_copied` |
| cheeky gumdrop | error | no such user: «user» | `helper/src/ops.rs` `check_allowable_user` |
| cheeky periscope | error | account lookup returned a different UID | `helper/src/main.rs` `caller_from_sudo` |
| cheeky pickle | error | that is a classic token, whose 'repo' scope grants write access to every repository you can reach; make a fine-grained one, or store it anyway with: sv2 github token login --classic | `cli/src/credentials.rs` `check_token` |
| cheeky weasel | error | «…» is a sandbox account. | `helper/src/ops.rs` `reject_sandbox_caller` |
| chipper hourglass | error | «…»: «e» | `cli/src/agent.rs` `create` |
| chipper inkwell | usage error | --color takes its mode after '=': --color=WHEN | `cli/src/args.rs` `take_color` |
| clingy burr | warning | the git remote '«remote»' is left in «…»: «why» | `cli/src/repos.rs` `detach` |
| clumsy bumblebee | error | the workspace was not opened | `cli/src/migrate.rs` `migrate` |
| clumsy caravel | error | regex is not part of a policy: use literal, subpath or prefix | `common/src/policy.rs` `filter` |
| clumsy dumpling | error | «…» is a symbolic link; give the directory itself. | `cli/src/migrate.rs` `open_source` |
| clumsy foghorn | error | cannot stat: «e» | `cli/src/repair.rs` `take_group` |
| clumsy kumquat | usage error | which repository? Name it as OWNER/REPO | `cli/src/args.rs` `parse_deploy_key` |
| clumsy puffin | usage error | sv2 policy: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse` |
| communal toothbrush | error | this git repository is shared with the sandbox, which can change its settings so that any git command you run here, or your shell prompt or editor runs, starts a program as you. Safer: run sv2 from a clone of your own, outside the workspace«switch» | `cli/src/shell.rs` `shared_repo_warning` |
| contrite buttonhook | error | read «path»: «e» | `helper/src/ops.rs` `read_kept_policy` |
| contrite chandelier | error | «…» has no inheritable ACL to copy | `cli/src/repair.rs` `from_root` |
| contrite lozenge | error | --from makes a policy from a policy; a component starts from the template | `cli/src/policies.rs` `new` |
| contrite muffin | error | this Mac's sshd listens on port «…», which the sandbox file of profile '«profile»' does not close; run: sv2 profile add «profile» | `helper/src/ops.rs` `ports_left_open_error` |
| contrite rutabaga | error | cannot run /bin/launchctl: «err» | `helper/src/launch.rs` `stage1` |
| contrite squid | error | no profile named '«profile»'; create it with: sv2 profile add «profile» | `cli/src/main.rs` `ensure_profile` |
| counterfeit sixpence | error | the sandbox did not answer with one ed25519 public key. | `cli/src/credentials.rs` `public_key` |
| cracked compass | error | cannot use the git repository of this directory: «…» | `cli/src/sync.rs` `find` |
| cranky bandicoot | error | unknown «noun» '«name»' | `cli/src/agent.rs` `open` |
| cranky earwig | error | its account has an unexpected name | `cli/src/policies.rs` `kept_for` |
| cranky porcupine | error | «…» is outside every form | `common/src/shadow.rs` `collect` |
| cranky turnip | error | system_prompt config key '«key»' must be lower case words joined by '.', '_' or '-' | `cli/src/agent.rs` `parse` |
| cranky unicycle | error | registry line «lineno»: bad host uid | `helper/src/registry.rs` `parse` |
| crestfallen albatross | error | «…» is your home directory or holds it, not a sandvault 1 workspace. «…» | `cli/src/migrate.rs` `source_path` |
| crestfallen capybara | error | chdir /: «e» | `helper/src/main.rs` `run` |
| crestfallen hourglass | error | «path» is missing; «fix» / read «path»: «e» / «path» is version «v» and this helper writes version «wanted»; «fix» / «path» carries no version; «fix» | `helper/src/ops.rs` `check_installed_files` |
| crestfallen ocelot | error | --owner must be a GitHub user or organization name | `cli/src/main.rs` `main` |
| crestfallen scallop | usage error | «what» is not valid UTF-8 | `cli/src/args.rs` `utf8` |
| crowded carousel | usage error | --every-session shows every session: give it without -p or --session | `cli/src/args.rs` `parse_audit` |
| crowded turnstile | error | «id» is the start of «…» sessions; give more of the ID | `cli/src/audit/show.rs` `resolve_session` |
| crumpled almanac | error | not a file of denials as sv2 audit --save writes them: «…» | `cli/src/audit/denials.rs` `malformed` |
| crumpled bindweed | usage error | … | `cli/src/args.rs` `profile_options` |
| dapper cabbage | error | registry line «lineno»: bad id | `helper/src/registry.rs` `parse` |
| dapper cauldron | error | line «line»: «…» is not where an operation or a filter may be | `common/src/shadow.rs` `rule` |
| dapper mackerel | error | No previously unused user ID is available. Reusing an ID could grant the sandbox access to orphaned files. Search the Internet for "macOS UID reuse and orphaned files" for solutions. | `helper/src/registry.rs` `allocate_id` |
| dapper okapi | usage error | unknown option '«a»' | `cli/src/args.rs` `parse_migrate` |
| dapper pangolin | error | unexpected ACL entry: «line» | `cli/src/repair.rs` `inherited_acl_text` |
| dawdling albatross | error | sandbox-exec did not load «what» within «…» seconds | `cli/src/policies.rs` `load` |
| dawdling lamppost | error | cannot run sudo: «e» | `cli/src/credentials.rs` `gh_token` |
| dawdling lozenge | error | the policy includes "«name»", which this helper does not have | `common/src/policy.rs` `render_items` |
| dawdling porcupine | error | the text ends inside a form: expected «what» | `common/src/policy.rs` `next` |
| dawdling tortoise | error | «…»: «e» | `cli/src/agent.rs` `refuse_if_sandbox_writable_as` |
| deaf switchboard | error | cannot read from git: «e» | `cli/src/repo.rs` `read_line` |
| diffident quill | error | cannot read «shown»: «e» | `cli/src/audit/denials.rs` `read` |
| dithering dormouse | error | unsupported path | `cli/src/repair.rs` `resolve` |
| dithering flagon | error | «DEFAULT_POLICY» has «slots» places for folders, not one | `cli/src/wizard.rs` `render` |
| dithering gazebo | error | fchflags: «…» | `helper/src/sys.rs` `fchflags` |
| dithering hourglass | error | internal error: entry vanished. | `helper/src/ops.rs` `add_profile` |
| dithering pelican | error | «…» is more than «MAX_DEPTH» directories deep; does a link in it lead back to it? | `cli/src/home.rs` `walk` |
| doleful abacus | error | unknown verb '«verb»' for mode '«mode»' | `helper/src/main.rs` `run` |
| doleful ferret | usage error | unexpected '«r»' | `cli/src/args.rs` `parse_gh_token` |
| doleful figurine | error | «…»: «e» | `cli/src/policies.rs` `write_new` |
| doleful flagon | error | «r» is built in and cannot be «verb»; a policy or component of yours can include it, and add rules after it: (include "«r»") | `cli/src/policies.rs` `refuse_builtin` |
| doleful meerkat | error | string contains a NUL byte | `helper/src/sys.rs` `cstring` |
| doleful radish | error | «…»: «e» | `cli/src/repair.rs` `target` |
| doubtful cartographer | usage error | «…» is given twice; give it once | `cli/src/args.rs` `read_options` |
| drowsy aardvark | error | an answer sv2 does not know: «rest» | `cli/src/wizard.rs` `read_back` |
| drowsy archivist | error | this session's denials are recorded, but its first ones may be missed: «why» | `cli/src/audit/recorder.rs` `started` |
| drowsy basilisk | error | limit of «MAX_PROFILES_PER_USER» profiles per user reached. | `helper/src/ops.rs` `add_profile` |
| drowsy bobbin | error | cannot read the directory: «…» | `cli/src/repair.rs` `list` |
| drowsy bumblebee | error | unsafe value for the «key» in a sandbox profile | `common/src/policy.rs` `parts` |
| drowsy buttonhook | usage error | … | `cli/src/args.rs` `parse_host` |
| drowsy hornpipe | error | cannot render a sandbox profile for an invalid name | `helper/src/sandbox.rs` `render` |
| drowsy ledger | error | cannot create «…»: «e» | `cli/src/audit.rs` `write` |
| drowsy marionette | error | sandbox-exec did not load «what» within «…» seconds | `cli/src/probe.rs` `start` |
| drowsy sextant | usage error | sv2 host: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_host` |
| dusty almanac | error | cannot create «…»: «e» | `cli/src/audit/store.rs` `dir` |
| dusty harpsichord | error | cannot read «…»: «e» | `cli/src/settings.rs` `load_from` |
| dyslexic postman | error | '«rest»' is not a repository in a sandbox; the address is sv2::PROFILE/NAME | `cli/src/repo.rs` `parse` |
| earnest basilisk | error | stage2: bad arguments | `helper/src/launch.rs` `parse_stage2_args` |
| earnest parsnip | error | «HELPER_DIR» is not a root-only directory. | `helper/src/ops.rs` `install_helper_binary` |
| earnest platypus | error | open «path»: «e» (is sandvault2 installed? run: sv2 install) | `helper/src/sys.rs` `acquire_within` |
| earnest pocketwatch | usage error | sv2 profile: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse` |
| earnest scallop | error | «…»: «e» | `cli/src/migrate.rs` `migrate` |
| echoing gazebo | usage error | «w» gives the profile again; give it once | `cli/src/args.rs` `parse_audit` |
| empty dovecote | error | no record of session «id» and no denial of it saved; sv2 audit --session «id» reads the log for it | `cli/src/audit/show.rs` `save` |
| empty handcart | error | the sandbox's work was not fetched. It is still there; try: git fetch «remote» | `cli/src/sync.rs` `fetch` |
| errant cormorant | error | «what»: the repository's «…». Move its git directory into the workspace«hint» | `cli/src/shell.rs` `start` |
| evicted hermit | error | cannot use profile '«…»': see sv2 profile list, or sv2 doctor | `cli/src/repo.rs` `remote_helper` |
| fainting periscope | error | «LOG» stream stopped«…» | `cli/src/audit/recorder.rs` `ready` |
| fastidious alpaca | error | cannot read the output of «program»: «e» | `helper/src/sys.rs` `run_command_timed` |
| fastidious clarinet | error | «…»: «e» | `cli/src/policies.rs` `ensure_dir` |
| fastidious cuttlefish | error | cannot read the ACL of «…»: «e» | `cli/src/repair.rs` `from_root` |
| fastidious dumpling | error | «r» has a rule that does not do what it seems to: | `cli/src/policies.rs` `refusal` |
| fastidious gherkin | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `show` |
| fastidious gramophone | error | "«path»" is not an absolute path: start it with /, $HOME or $WORKSPACE | `common/src/policy.rs` `check_path` |
| fastidious scarecrow | usage error | sv2 audit suggest leaves known noise out: it takes no --all | `cli/src/args.rs` `parse_audit` |
| fickle canoe | error | system_prompt flag '«flag»' is not a long option | `cli/src/agent.rs` `parse` |
| fickle capybara | error | registry line «lineno»: bad next-id | `helper/src/registry.rs` `parse` |
| fickle ferret | error | read «…»: «e» | `helper/src/ops.rs` `install_helper_binary` |
| fickle inkwell | error | '«op»' is not an operation | `common/src/policy.rs` `check_operation` |
| fidgety ombudsman | usage error | «flag» gives the profile again: it was given before sv2 «command»; give it once | `cli/src/args.rs` `take_profile` |
| fidgety periscope | error | cannot follow the system log with «LOG» stream: «e» | `cli/src/audit/recorder.rs` `start` |
| fidgety portrait | error | the work in '«name»' changed while it was being saved, or not all of it arrived; nothing was removed. Try again | `cli/src/repos.rs` `arrive` |
| flabbergasted toucan | error | -b and --browser are gone: a profile now has a browser, which a command of any of its sessions starts for itself with sv-browser run COMMAND. To give profile '«profile»' the browser, run: sv2 profile set «profile» --browser=«name» | `cli/src/main.rs` `browser_option_gone` |
| flustered barnacle | error | "«s»" does not name a policy or component: write «REF_FORMS», NAME being 1-32 characters from a-z, 0-9 and - | `common/src/policy.rs` `form` |
| flustered dormouse | error | no unprivileged account named «LOAD_TEST_ACCOUNT» to test the profile as. | `helper/src/ops.rs` `validate_sandbox_profile` |
| flustered earwig | error | --again makes again a policy of yours that sv2 policy new made; «r» is not one | `cli/src/policies.rs` `new_again` |
| flustered flagon | error | «what»: «…» | `helper/src/sys.rs` `open_dir_at` |
| flustered foghorn | error | Homebrew could not install «name» («status»). Fix that«…» | `cli/src/main.rs` `ensure_installed` |
| flustered locket | error | rmdir «name»: Operation not permitted | `helper/src/sys.rs` `rmdir_at` |
| flustered tollbooth | error | the «group» group is missing or was not created by sv2; an admin must run: sv2 install | `helper/src/ops.rs` `check_group_is_ours` |
| forbidden marmot | error | macOS refused to change the account: «PERMISSION», and it has been refused. Run 'tccutil reset SystemPolicySysAdminFiles' so that macOS asks again, run this command again, and answer "Allow". | `helper/src/ds.rs` `refused_message` |
| forgetful periscope | error | who am I? | `cli/src/policies/replay.rs` `check_replay` |
| forgetful satchel | usage error | a file to write | `cli/src/args.rs` `parse_audit` |
| forgetful sundial | warning | cannot note that profile '«…»' holds «what», so «so»: «e» | `cli/src/credentials.rs` `gh_token` |
| forlorn abacus | usage error | --from needs a path | `cli/src/args.rs` `parse_migrate` |
| forlorn flagon | error | includes "«inc»", which includes it back: «…» -> «inc» | `common/src/policy.rs` `expand_one` |
| forlorn gatepost | usage error | «a» needs a path: «a» PATH | `cli/src/args.rs` `read_options` |
| forlorn kumquat | error | «SSHD» -G failed («…») / «SSHD» -G failed («…»): «said» | `helper/src/ops.rs` `validate_sshd_dropin` |
| forlorn lighthouse | error | cannot run sudo: «e» | `cli/src/credentials.rs` `gh_token` |
| forlorn macaroon | error | a ) that closes nothing | `common/src/policy.rs` `form` |
| forlorn parsnip | error | a file with no directory | `cli/src/policies.rs` `new_again` |
| forlorn thimble | error | not an ordinary file of yours afterwards | `cli/src/repair.rs` `take_ownership` |
| frazzled abacus | usage error | … | `cli/src/args.rs` `profile_options` |
| frazzled barnacle | error | a file with no directory | `cli/src/policies.rs` `edit_inner` |
| frazzled cuttlefish | error | sv2-helper not found beside «…» | `cli/src/main.rs` `bundled_helper` |
| frazzled hornpipe | error | «program» «…» failed («…»): «…» | `helper/src/sys.rs` `run_ok` |
| frazzled lighthouse | error | «…»: «e» | `cli/src/policies.rs` `read` |
| frazzled mongoose | error | «SSHD» -G did not answer. | `helper/src/ops.rs` `find_ssh_ports` |
| frazzled nutmeg | error | cannot ask the questions: «e» | `cli/src/wizard.rs` `ask` |
| frazzled ottoman | usage error | --owner must be a GitHub user or organization name | `cli/src/args.rs` `parse_gh_token` |
| fretful barnacle | error | stage2: bad arguments | `helper/src/launch.rs` `parse_stage2_args` |
| fretful foghorn | error | cannot change group: «…» | `cli/src/repair.rs` `take_group` |
| fretful jackdaw | error | rename «tmp» to «dst»: «e» | `helper/src/sys.rs` `write_atomic` |
| fretful turnip | error | expected a form that starts with ( | `common/src/policy.rs` `form` |
| frisky clarinet | error | cannot read an ACL: «…» | `cli/src/repair.rs` `bytes` |
| frisky colander | error | no workspace for profile '«profile»'; create it with: sv2 profile add «profile» | `cli/src/repair.rs` `open_workspace` |
| frisky dirigible | error | «…»: «e» | `cli/src/home.rs` `examine` |
| frisky dumpling | error | fsync «tmp»: «e» | `helper/src/sys.rs` `write_atomic` |
| frisky hourglass | error | a string must be inside a filter, such as (subpath "...") | `common/src/policy.rs` `rule` |
| frisky ocelot | error | it is written for schema «…», and this sv2 reads schema «SCHEMA» | `cli/src/browser.rs` `parse` |
| frisky okapi | error | env may not set '«name»': names are upper case, and those sv2 sets itself are taken | `cli/src/agent.rs` `parse` |
| frisky platypus | error | rmdir «name»: «err» | `helper/src/sys.rs` `try_rmdir_at` |
| fussy semaphore | error | cannot follow the log for '«…»' | `cli/src/audit/recorder.rs` `predicate` |
| fussy weathervane | usage error | unexpected '«v»' after the topic | `cli/src/args.rs` `parse_help` |
| gallant basilisk | error | line «line»: a form does not start with a name | `common/src/shadow.rs` `collect` |
| gallant bumblebee | error | «…»: «e» | `cli/src/policies.rs` `tempdir` |
| gallant camshaft | error | lock «path»: «err» | `helper/src/sys.rs` `acquire_within` |
| gallant chinchilla | error | '«s»' in install.host.binary: the host's install is outside the sandbox home, so the path starts with {brew}/ or / | `cli/src/browser.rs` `parse` |
| gallant clarinet | error | cannot read the policy from standard input: «e» | `helper/src/ops.rs` `read_policy_from_stdin` |
| gallant locket | error | cannot find your home directory | `cli/src/home.rs` `state` |
| gangly ocarina | error | line «number» of a built-in has a deny whose operations are not on its first line | `common/src/policy.rs` `tag_denies` |
| garbled telegraph | error | cannot record this session's denials: «e» | `cli/src/audit/recorder.rs` `started` |
| garrulous periwinkle | usage error | unexpected '«…»' after the shell | `cli/src/args.rs` `parse_completions` |
| giddy aardvark | error | cannot run sudo: «e» | `cli/src/clipboard.rs` `copy` |
| giddy nutmeg | error | the sandbox's clipboard holds «…» bytes, more than the «MAX_COPY» that sv2 clipboard copy takes; your clipboard was not changed | `cli/src/clipboard.rs` `check_copied` |
| giddy okapi | usage error | sv2 profile: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse` |
| giddy pelican | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `remove` |
| giddy periscope | error | «from» and «to» are not the same kind: a rename keeps a policy a policy and a component a component | `cli/src/policies.rs` `rename` |
| giddy porcupine | error | the operation default is not part of a policy: every profile starts from (deny default) | `common/src/policy.rs` `check_operation` |
| gilded teaspoon | error | could not put the text on your clipboard («status», see above). | `cli/src/clipboard.rs` `copy` |
| glass aquarium | error | not cloned to «…»: a sandbox can write there, and could make your git run programs. Name a directory outside the workspaces | `cli/src/repos.rs` `clone` |
| gleeful aardvark | error | cannot run /usr/bin/osascript: «e» | `cli/src/clipboard.rs` `paste` |
| gleeful armadillo | error | the source cannot be / | `cli/src/migrate.rs` `source_path` |
| gleeful camshaft | error | with its includes it is «total» bytes, and the helper takes at most «…» KiB | `common/src/policy.rs` `expand_placed` |
| gleeful compass | error | cannot find my own executable: «e» | `cli/src/main.rs` `bundled_helper` |
| glum albatross | error | /usr/bin/osascript did not end cleanly: «e» | `cli/src/clipboard.rs` `copy` |
| glum flugelhorn | error | could not remove «name» from the «group» group | `helper/src/ds.rs` `purge_member` |
| glum hedgehog | error | do not run sv2 as root or with sudo; it asks for sudo itself when needed | `cli/src/main.rs` `main` |
| glum narwhal | error | your clipboard has no text; nothing was pasted | `cli/src/clipboard.rs` `paste` |
| glum seahorse | error | sv2-helper is run by sv2; see: sv2 --help | `helper/src/main.rs` `run` |
| glum trombone | error | read «path»: «e» | `helper/src/ops.rs` `read_kept_policy` |
| grandiose hatstand | error | «flag» «given» names the whole workspace of profile '«profile»': use «…» instead | `cli/src/settings.rs` `change_writes` |
| gregarious bandicoot | usage error | sv2 doctor: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse` |
| gregarious cormorant | error | includes "«inc»", and you have no «what» of that name; sv2's is "«builtin_ref»" / includes "«inc»", and you have no «what» of that name | `common/src/policy.rs` `expand_one` |
| gregarious lamplighter | usage error | --every-session is for sv2 audit watch, which shows the sessions of this terminal and those started after it without it | `cli/src/args.rs` `parse_audit` |
| gregarious spatula | error | «r» has «n» rules that do not do what they seem to: | `cli/src/policies.rs` `refusal` |
| gregarious ukulele | error | cannot clear set-ID bits: «…» | `cli/src/repair.rs` `take_ownership` |
| grounded balloon | error | cannot send your commits to the sandbox | `cli/src/sync.rs` `before` |
| grumpy bandicoot | error | «…» is neither a file nor a directory | `cli/src/home.rs` `walk` |
| grumpy bassoon | usage error | --classic takes no --owner or --days: GitHub's form for a classic token has neither | `cli/src/args.rs` `parse_gh_token` |
| grumpy croquet | error | fcntl: «…» | `helper/src/sys.rs` `keep_across_exec` |
| grumpy gondola | error | registry line «lineno»: duplicate account | `helper/src/registry.rs` `parse` |
| grumpy parsnip | usage error | sv2 uninstall: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_uninstall` |
| halfhearted boomerang | error | the clone was made, but not all of the sandbox's work was fetched: «why». Try: git fetch «remote» | `cli/src/repos.rs` `clone` |
| haphazard anvil | error | the sandbox's clipboard is empty; your clipboard was not changed | `cli/src/clipboard.rs` `check_copied` |
| haphazard canoe | error | «user» is the account that keeps the name of «WORKSPACE_ROOT» taken; nobody uses it. | `helper/src/ops.rs` `check_allowable_user` |
| haphazard ferret | error | a string may not contain a control character | `common/src/policy.rs` `tokenize` |
| haphazard seahorse | usage error | «a» is gone: a profile now has a browser, which a command of any of its sessions starts for itself with sv-browser run COMMAND | `cli/src/args.rs` `read_options` |
| haphazard squid | error | this directory is not a checkout of a GitHub repository; name one: sv2 github token url OWNER/REPO | `cli/src/main.rs` `main` |
| hapless earwig | usage error | unknown option '«w»' | `cli/src/args.rs` `parse_deploy_key` |
| hapless flagon | error | cannot run sudo: «e» | `cli/src/credentials.rs` `gh_token` |
| hapless gherkin | usage error | «name» needs a value | `cli/src/args.rs` `parse_gh_token` |
| hapless hornpipe | error | cannot run /usr/bin/find: «e» | `cli/src/migrate.rs` `foreign_directories` |
| hapless mongoose | error | the token has characters a token does not have; paste it again | `cli/src/credentials.rs` `check_token` |
| hapless quokka | error | «name» is not installed, and its definition names no Homebrew package«…» | `cli/src/main.rs` `ensure_installed` |
| hapless teacup | error | profile '«profile»' is «…»; run: sv2 profile «…» «profile» | `helper/src/launch.rs` `stage1` |
| harried lighthouse | error | «…»: «e» | `cli/src/policies.rs` `rename` |
| harried locket | error | could not drop privileges to «account» | `helper/src/sys.rs` `become_user` |
| harried pretzel | error | cannot write «…»: «e» | `cli/src/migrate.rs` `migrate` |
| harried rutabaga | error | cannot find your home directory | `cli/src/credentials.rs` `key_copy_path` |
| hasty croquet | error | stage2: bad arguments | `helper/src/launch.rs` `parse_stage2_args` |
| hasty gumdrop | error | no account for UID «uid» | `cli/src/repair.rs` `current_user` |
| hasty porcupine | error | «path»: «e» | `cli/src/policies.rs` `kept_for` |
| headstrong bulldozer | usage error | --force lets --save replace its FILE: give it with --save FILE | `cli/src/args.rs` `parse_audit` |
| hesitant beanstalk | error | a group named «SANDBOX_GROUP» already exists ('«real»') and was not created by sv2; refusing to use it. | `helper/src/ops.rs` `ensure_sandbox_group` |
| hesitant clarinet | error | «…» is where sv2 keeps its own workspaces, not a sandvault 1 workspace. «…» | `cli/src/migrate.rs` `source_path` |
| hesitant dumpling | error | that is not a fine-grained GitHub token (they begin with github_pat_) | `cli/src/credentials.rs` `check_token` |
| hesitant meerkat | error | «…»: «e» | `cli/src/agent.rs` `create` |
| hesitant unicycle | error | brew must name one formula or one cask | `cli/src/agent.rs` `parse` |
| hobnobbing sextant | usage error | «flag» gives the profile again: it was given before sv2 run; give it once | `cli/src/args.rs` `read_options` |
| hollow pinecone | error | cannot read «shown»: it is not a file | `cli/src/audit/denials.rs` `read` |
| hollow weathervane | usage error | «flag»= needs a path: «flag»=PATH | `cli/src/args.rs` `read_options` |
| homeless satchel | usage error | --save writes the denials of one session: give it with --session ID, as sv2 audit lists them | `cli/src/args.rs` `parse_audit` |
| homeless tumbleweed | error | cannot find your home directory in the account record | `cli/src/settings.rs` `apply` |
| homesick lantern | error | cannot find your home directory | `cli/src/audit.rs` `begin_with` |
| homesick pelican | error | an account named «RESERVED_ACCOUNT» already exists, and sandvault2 did not create it. sandvault2 keeps its workspaces in «WORKSPACE_ROOT», which is that account's home folder. Rename or delete the account, then run the install again. | `helper/src/ops.rs` `reserve_workspace_name` |
| homesick suitcase | error | cannot make a repository in «…» to save '«name»' in: «why» | `cli/src/repos.rs` `new_place` |
| hopeful caravel | error | '«both»' is in both no_inject and inject_last | `cli/src/agent.rs` `parse` |
| hopeful cobbler | error | the sandbox could not keep the text in its clipboard («status», see above) | `cli/src/clipboard.rs` `paste` |
| hopeful cuttlefish | error | sandbox-exec does not load «what»: «…» | `cli/src/policies.rs` `load` |
| hopeful parsnip | error | sandvault2 is not installed. | `helper/src/ops.rs` `user_deny` |
| hopeful tortoise | error | you are not in the «ALLOWED_GROUP» group; an admin must run: sv2 host user allow USER | `cli/src/main.rs` `explain_call_failure` |
| hopeful turnip | error | rendered sandbox profile does not load: «…» | `helper/src/ops.rs` `validate_sandbox_profile` |
| hopeful unicycle | error | it has neither [install.host] nor [install.guest], so there is no program to run | `cli/src/agent.rs` `parse` |
| huffy cobbler | error | registry line «lineno»: next-id out of range | `helper/src/registry.rs` `parse` |
| huffy inkwell | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `placed_of` |
| huffy nutmeg | error | write «tmp»: «e» | `helper/src/sys.rs` `write_atomic` |
| huffy rutabaga | error | cannot run «…»: «e» | `cli/src/migrate.rs` `stop_v1` |
| idle trellis | warning | --write-dir and --write-repo «whose» have no effect: the session writes the whole workspace | `cli/src/main.rs` `run` |
| illegible nametag | error | sv2 cannot save the repository '«…»' in ~/repos of the sandbox, because of its name: rename it in a session, with letters, digits, '.', '_' and '-' only | `cli/src/repos.rs` `save_all` |
| impatient marionette | error | «SANDBOXED» under the profile ended before sv2 was done asking: «err» | `cli/src/probe.rs` `finish` |
| impatient weathercock | usage error | sv2 audit watch shows what happens from now on: it takes no --last | `cli/src/args.rs` `parse_audit` |
| impish chinchilla | error | «typed»: write a folder as a path from / or ~ | `cli/src/wizard.rs` `folder` |
| impish pangolin | error | read «path»: «e» | `helper/src/ops.rs` `check_ssh_ports_closed` |
| impostor weathervane | error | the sandvault 1 account «account» has the user ID «v1_uid», which is root's or yours; sv2 stops no process of it. | `cli/src/migrate.rs` `stop_v1` |
| indecisive surveyor | usage error | … | `cli/src/args.rs` `profile_options` |
| indelible marmot | error | cannot forget that it was copied there («e»). | `cli/src/home.rs` `prune_from` |
| indignant cabbage | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `rename` |
| indignant compass | error | description must be one line of plain text, at most «MAX_DESCRIPTION» characters | `cli/src/agent.rs` `check_description` |
| indignant jackdaw | usage error | sv2 «command»: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_host` |
| indignant omelette | error | "«address»" is not an address: write *:PORT or localhost:PORT, with PORT a number or * | `common/src/policy.rs` `check_address` |
| indignant pickle | error | unexpected arguments | `helper/src/main.rs` `no_args` |
| indignant weasel | error | '«s»' in «what»: the host's install is outside the sandbox home, so the path starts with {brew}/ or / | `cli/src/agent.rs` `parse` |
| intrepid alpaca | error | the registry lists profile '«profile»' for another user named «…»; an admin must remove it. | `helper/src/ops.rs` `add_profile` |
| intrepid armadillo | error | read «path»: «e» (is sandvault2 installed? run: sv2 install) | `helper/src/ops.rs` `load_registry` |
| intrepid bellows | error | SUDO_UID is out of range | `helper/src/main.rs` `caller_from_sudo` |
| intrepid griffin | error | usage: launch NAME session UUID [write DIR]... -- COMMAND [ARGS...] | `helper/src/launch.rs` `split_launch_args` |
| intrepid radish | error | cannot run /usr/bin/osascript: «e» | `cli/src/clipboard.rs` `copy` |
| intrepid saxophone | error | invalid profile name '«profile»' | `helper/src/launch.rs` `stage1` |
| jammed turnstile | error | cannot run «…»: «err» | `cli/src/repo.rs` `remote_helper` |
| jaunty barnacle | error | «CAVEAT_KEY» needs what to warn of after it, on the same line | `common/src/policy.rs` `caveats_in` |
| jaunty gondola | usage error | '«word»' is short for '«one»', which must be written in full | `cli/src/args.rs` `resolve` |
| jaunty jackdaw | error | a policy may be at most «…» KiB, and this one is «…» bytes | `common/src/policy.rs` `parse` |
| jaunty mandolin | usage error | --native does not apply to shell: there is nothing to install | `cli/src/args.rs` `parse_run` |
| jaunty pangolin | error | cannot tell which profiles use «r», so it is left as it is | `cli/src/policies.rs` `in_use` |
| jaunty weasel | error | binary '«s»' is not a plain path | `cli/src/agent.rs` `parse_candidate` |
| jealous padlock | error | cannot write in «…»: «e» | `cli/src/sync.rs` `lock` |
| jittery canoe | error | «…»: «e» | `cli/src/agent.rs` `create` |
| jittery colander | error | '«p»' is not a plain Homebrew package name | `cli/src/browser.rs` `parse` |
| jittery foghorn | error | «r» was not made by sv2 policy new (it records no answers); edit it with: sv2 policy edit «r» | `cli/src/policies.rs` `new_again` |
| jittery marionette | usage error | unknown agent '«agent»' | `cli/src/args.rs` `parse_run` |
| jittery metronome | error | unexpected arguments | `helper/src/main.rs` `run` |
| jittery periscope | error | «what» must list between 1 and 8 paths | `cli/src/agent.rs` `parse` |
| jovial chinchilla | error | cannot find your home directory for the log | `cli/src/report.rs` `open_or_terminal` |
| jovial muffin | error | «…»: «e» | `cli/src/policies.rs` `edit_inner` |
| jovial porcupine | error | cannot examine «…»: «e» | `cli/src/agent.rs` `sandbox_can_write` |
| jovial thimble | error | user name '«…»' has characters or a length sandvault2 does not support | `helper/src/main.rs` `caller_from_sudo` |
| jovial tortoise | error | the policy is not valid UTF-8. | `helper/src/ops.rs` `read_policy_from_stdin` |
| kinked hosepipe | error | cannot record this session's denials: «e» | `cli/src/audit/recorder.rs` `started` |
| lackadaisical basilisk | error | invalid profile name '«profile»' | `helper/src/ops.rs` `profile_remove` |
| lackadaisical bumblebee | error | the definition of «name» has no install on this Mac ([install.host])«…» | `cli/src/main.rs` `ensure_installed` |
| lackadaisical jackdaw | error | «…»: «e» | `cli/src/migrate.rs` `open_source` |
| lackadaisical saxophone | error | «to» is a name sv2 keeps for its own | `cli/src/policies.rs` `rename` |
| lackadaisical thimble | error | cannot run sudo: «e» | `cli/src/credentials.rs` `deploy_key` |
| languid anvil | error | «…» is not a directory | `cli/src/home.rs` `source` |
| languid bumblebee | error | «…»: «e» | `cli/src/policies.rs` `read` |
| languid figurine | error | install.host.binary must list between 1 and 8 paths | `cli/src/browser.rs` `parse` |
| languid quokka | error | that is an OAuth or app token, not a fine-grained personal access token | `cli/src/credentials.rs` `check_token` |
| languid saxophone | error | sv2-helper is run by sv2; see: sv2 --help | `helper/src/main.rs` `run` |
| lanky albatross | error | remove «path»: «e» | `helper/src/sys.rs` `remove_file` |
| lanky alpaca | error | the browser «name» needs «…», which is not there | `cli/src/main.rs` `browser_ready` |
| lanky earwig | error | expected exactly one argument: «what» | `helper/src/main.rs` `one_arg` |
| lanky lamppost | error | the helper did not list the profile it just created | `cli/src/migrate.rs` `migrate` |
| lanky wombat | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `show` |
| leaky dinghy | error | cannot run «…»: «e» | `cli/src/sync.rs` `fetch` |
| leaky inkpot | error | cannot write «…»: «e» | `cli/src/audit/store.rs` `write` |
| lenient turnstile | error | a read the test profile denies was not refused | `cli/src/audit/recorder.rs` `probe` |
| lingering houseguest | warning | cannot delete «ARRIVED» in «…»: «why» | `cli/src/repos.rs` `keep` |
| lingering marmot | error | processes of the sandvault 1 account «account» are still running after sv2 tried to stop them; stop them yourself, then run sv2 profile migrate again: «by_hand». | `cli/src/migrate.rs` `stop_v1` |
| listless cormorant | error | registry: missing next-id | `helper/src/registry.rs` `parse` |
| listless cuttlefish | error | the helper did not list the profile it just created | `cli/src/main.rs` `ensure_profile` |
| listless figurine | error | bad directory path «path» | `helper/src/sys.rs` `ensure_root_dir` |
| listless gherkin | warning | cannot write «…»: «e» | `cli/src/home.rs` `sync_from` |
| listless locket | error | a policy may not allow «op»: it would undo the deny on «wide» that every profile ends with; allow «wide» instead | `common/src/policy.rs` `check_operation` |
| lofty abacus | usage error | unknown color mode '«mode»': use «…» | `cli/src/args.rs` `take_color` |
| lofty cabbage | error | "«path»" has a . or .. in it | `common/src/policy.rs` `check_path` |
| lofty colander | error | a built-in policy has an unfilled placeholder «…» | `common/src/policy.rs` `fill_placeholders` |
| lofty lozenge | error | pgrep failed: «…» | `helper/src/ops.rs` `processes_remain` |
| lofty pretzel | error | tar could not read «…» («p») | `cli/src/home.rs` `send` |
| lofty rutabaga | error | «program» must not run as root here | `helper/src/sys.rs` `command_as` |
| lofty saxophone | error | «ACCEPT_KEY» goes on the line above a rule or an include, with nothing but comments between | `common/src/policy.rs` `accepts` |
| lofty weasel | error | line «start»: a string is not closed with " | `common/src/shadow.rs` `quoted` |
| loitering pelican | error | another sv2 command«…» has not finished after «…» seconds; try again when it has. | `helper/src/sys.rs` `acquire_within` |
| lopsided accordion | usage error | --classic is for login only | `cli/src/args.rs` `parse_gh_token` |
| lopsided hourglass | usage error | --last takes a time such as 30m, 2h or 7d, up to 30d, not '«v»' | `cli/src/args.rs` `parse_audit` |
| lumbering ferret | error | cannot run «…»: «e» | `cli/src/main.rs` `brew_install` |
| lumbering lobster | usage error | sv2 install: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_install` |
| lumbering turnip | error | «…» has an entry whose name is not UTF-8 | `cli/src/home.rs` `walk` |
| lumbering unicycle | error | the installed helper or its files are out of date; an admin must run: sv2 install | `cli/src/main.rs` `explain_call_failure` |
| marooned metronome | error | «program» «…» had not finished after «…» minutes, and was stopped; run the removal again. | `helper/src/ops.rs` `sandbox_run_succeeds` |
| marooned stethoscope | error | sv2 audit reads your Mac's system log, which a sandbox cannot: run it on your Mac, in a terminal outside the sandbox | `cli/src/audit/show.rs` `can_audit` |
| meandering albatross | error | the directory vanished | `cli/src/policies.rs` `new` |
| meandering chinchilla | error | cannot run an editor: «e» | `cli/src/policies.rs` `run_editor` |
| meandering lamppost | error | profile '«profile»' is «…»; finish with: sv2 profile «…» «profile» | `cli/src/migrate.rs` `migrate` |
| meandering lighthouse | error | profile '«profile»' is «…»; finish with: sv2 profile «verb» «profile» | `cli/src/main.rs` `ensure_profile` |
| meandering unicycle | error | «…» is not a plain file | `cli/src/policies.rs` `read` |
| meddlesome ferret | error | refusing «…» in '«…»': «why» so a sandbox could change «…». Keep «…» where only you or an administrator can write. | `cli/src/agent.rs` `refuse_if_sandbox_writable_as` |
| mellow bagpipe | error | cannot render a policy with an invalid name | `common/src/policy.rs` `parts` |
| mellow okapi | error | tar has no output | `cli/src/home.rs` `send` |
| mellow puffin | error | registry line «lineno»: duplicate profile | `helper/src/registry.rs` `parse` |
| mirthful beanstalk | error | fstat: «…» | `helper/src/sys.rs` `fstat` |
| mirthful clarinet | error | «kind» takes ip, tcp or udp first | `common/src/policy.rs` `filter` |
| mirthful colander | usage error | unknown command or agent '«first»' | `cli/src/args.rs` `parse` |
| mirthful mongoose | error | «…» is not a directory | `cli/src/migrate.rs` `open_source` |
| mirthful pancake | error | cannot wait for sandbox-exec: «e» | `cli/src/policies.rs` `load` |
| mirthful seahorse | error | «path»: «e» | `cli/src/repair.rs` `open_workspace` |
| mischievous flugelhorn | error | # forms, such as the pattern #"..." of regex, are not part of a policy | `common/src/policy.rs` `tokenize` |
| mischievous thimble | error | SUDO_UID is not set; run through sudo | `helper/src/main.rs` `caller_from_sudo` |
| misplaced caravan | error | «…» does not look like a sandvault 1 workspace: it has neither _sandvault nor SANDVAULT-README.md, and everything in it would move. | `cli/src/migrate.rs` `migrate` |
| misplaced lantern | error | «what»: «e»«hint» | `cli/src/shell.rs` `start` |
| misprinted ticket | error | '«name»' is not a name of a repository; see: sv2 repo list | `cli/src/repos.rs` `check_name` |
| missing trowel | error | git is not installed, and this needs it: xcode-select --install | `cli/src/sync.rs` `host_git` |
| mistaken identity | error | this repository has a git remote '«remote»' that is not the sandbox of profile '«profile»'; sv2 needs the name. Rename yours: git remote rename «remote» NEW-NAME | `cli/src/sync.rs` `remote` |
| moody scrapbook | error | cannot read «…»: «e» | `cli/src/audit/store.rs` `load` |
| mournful cobbler | usage error | sv2 profile: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse` |
| mournful gazebo | usage error | an argument is not valid UTF-8 | `cli/src/args.rs` `parse` |
| mournful nutmeg | error | registry line «lineno»: duplicate next-id | `helper/src/registry.rs` `parse` |
| mournful seahorse | error | «…»: «e» | `cli/src/home.rs` `source` |
| muddled abacus | error | not a session ID: «…» | `cli/src/audit.rs` `write` |
| muddled sextant | usage error | sv2 audit: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_audit` |
| muddled spyglass | usage error | … | `cli/src/args.rs` `profile_options` |
| muffled bagpipe | error | GitHub did not say what the token's scopes are | `cli/src/credentials.rs` `parse_scopes` |
| muffled foghorn | error | cannot read the system log with «LOG» show: «e» | `cli/src/audit/show.rs` `log_show` |
| mumbling lighthouse | error | «…» does not name a git directory: its first line is not 'gitdir: PATH' | `cli/src/shell.rs` `repo_dirs` |
| mumbling oracle | error | the sandbox's answer about its repositories makes no sense | `cli/src/sync.rs` `garbled` |
| mute gramophone | error | cannot write to git: «e» | `cli/src/repo.rs` `negotiate` |
| mute stenographer | error | cannot record this session's denials: «e» | `cli/src/audit/recorder.rs` `started` |
| nameless pelican | error | cannot write «shown»: give the name of a file | `cli/src/audit/denials.rs` `write` |
| napping sentinel | error | cannot record this session's denials: «e» | `cli/src/audit/recorder.rs` `started` |
| nervous bagpipe | error | processes of the sandvault 1 account «account» are running; run sv2 profile migrate in a terminal and it asks to stop them, or stop them yourself: «by_hand» | `cli/src/migrate.rs` `stop_v1` |
| nervous croquet | error | cannot run «SUDO»: «e» | `cli/src/main.rs` `list_profiles` |
| nervous doorknob | error | «…»: «e» | `cli/src/home.rs` `walk` |
| nervous gramophone | error | «…» is the workspace of a sandvault 1 profile named 'default', which is not sandvault 1's default workspace (/Users/Shared/sv-«user»); say which sv2 profile it goes to: sv2 profile migrate PROFILE --from «…» | `cli/src/migrate.rs` `migrate` |
| nervous griffin | error | '«s»' in «what»: the program's own installer puts it in the sandbox home, so the path starts with ~/ | `cli/src/agent.rs` `parse` |
| nervous hedgehog | error | reading it stopped after «…» entries: «e» | `cli/src/repair.rs` `read_names` |
| nervous quokka | error | profile '«profile»' is «…»; run: sv2 profile «…» «profile» | `helper/src/ops.rs` `active_entry` |
| nervous spatula | error | fchmod: «…» | `helper/src/sys.rs` `fchmod` |
| nervous wombat | error | '«flag»' is both bypass_flag and the system_prompt flag | `cli/src/agent.rs` `parse` |
| nomadic doormat | error | your account has no home directory | `cli/src/main.rs` `with_repos` |
| nonchalant figurine | error | unknown «noun» '«name»' | `cli/src/agent.rs` `open` |
| nonchalant hedgehog | error | «…» is not inside one of your workspaces («WORKSPACE_ROOT»/«host_user»/PROFILE) | `cli/src/repair.rs` `resolve` |
| nonchalant meerkat | error | the policy of profile '«profile»' gives it the iOS simulator, which needs Xcode and an iOS simulator runtime; the Command Line Tools alone have no simctl. Install Xcode, then: sudo xcode-select -s /Applications/Xcode.app | `cli/src/main.rs` `check_simctl` |
| nonchalant pangolin | error | unknown filter '«name»': a policy may use only «…» | `common/src/policy.rs` `filter` |
| nonchalant radish | error | sv2-helper is run by sv2; see: sv2 --help | `helper/src/main.rs` `run` |
| nonchalant sprocket | error | «path»: «e» | `cli/src/doctor.rs` `examine` |
| nonchalant unicycle | error | cannot make a directory in «…» | `cli/src/policies.rs` `tempdir` |
| nosy periscope | usage error | sv2 profile: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse` |
| nullified oracle | error | cannot ask the sandbox about a name with a NUL in it | `cli/src/probe.rs` `allows` |
| obstinate alpaca | error | «head» is not part of a policy, which holds only include, allow and deny | `common/src/policy.rs` `form` |
| obstinate cassowary | error | registry line «lineno»: host uid 0 | `helper/src/registry.rs` `parse` |
| obstinate cobbler | error | the last part of a profile needs «RULES» once | `common/src/policy.rs` `parts` |
| obstinate hedgehog | error | cannot run «SUDO»: «e» / cannot wait for «SUDO»: «e» | `cli/src/main.rs` `call_with` |
| obstinate lamppost | error | «file» is not a regular file | `cli/src/agent.rs` `read_script` |
| obstinate macaroon | usage error | missing agent name; try: sv2 run shell | `cli/src/args.rs` `parse_run` |
| obstinate umbrella | error | nothing moved: the sandvault 1 account «account» still runs. Run sv2 profile migrate again to stop it, or stop it yourself: «by_hand» | `cli/src/migrate.rs` `stop_v1` |
| obstinate unicycle | error | cannot find the current directory | `cli/src/repair.rs` `resolve` |
| open floorplan | error | this session can also change the «…» other project«s» in the sandbox of profile '«profile»'; keep projects apart with a profile for each | `cli/src/sync.rs` `before` |
| orphaned doormat | error | cannot find your home directory | `cli/src/main.rs` `ensure_profile` |
| orphaned tugboat | error | «…» names the shared git directory «named»: «e» | `cli/src/shell.rs` `repo_dirs` |
| overcautious lifeguard | error | the work in '«name»' was not saved, so nothing was removed: «why» | `cli/src/repos.rs` `arrive` |
| overloaded wheelbarrow | error | a session can be given at most «MAX_WRITE_DIRS» directories to write in, and this one has «…» (a git repository can take two: its worktree and its git directory): give fewer --write-dir or --write-repo, here or in profile '«profile»' (`sv2 profile show «profile»` shows its) | `cli/src/shell.rs` `start` |
| oversized ferret | error | sandbox-exec has a process ID that does not fit | `cli/src/probe.rs` `start` |
| overstuffed satchel | error | a session can be given at most «MAX_WRITE_DIRS» directories to write in | `helper/src/launch.rs` `check_writes` |
| patient walrus | error | macOS did not change the account within «…» seconds: «PERMISSION», and it is probably still asking. Answer "Allow", then run this command again. | `helper/src/ds.rs` `unanswered_message` |
| peckish basilisk | usage error | unknown option '«a»' | `cli/src/args.rs` `read_options` |
| peckish crankshaft | error | line «line»: a ) that closes nothing | `common/src/shadow.rs` `read` |
| peckish flagon | error | stage2: bad arguments | `helper/src/launch.rs` `parse_stage2_args` |
| peckish heron | error | «r» is the [sandbox] rules of a definition and cannot be «verb» here; change the file in the definition's directory instead | `cli/src/policies.rs` `refuse_builtin` |
| pensive bagpipe | error | stage2: bad arguments | `helper/src/launch.rs` `parse_stage2_args` |
| pensive blunderbuss | error | cancelled; nothing was written | `cli/src/wizard.rs` `ask` |
| pensive chinchilla | error | no account has UID «uid» | `helper/src/main.rs` `caller_from_sudo` |
| pensive crankshaft | error | usage: launch NAME session UUID [write DIR]... -- COMMAND [ARGS...] | `helper/src/launch.rs` `split_launch_args` |
| pensive dumpling | error | invalid profile name '«profile»' | `helper/src/ops.rs` `active_entry` |
| pensive gondola | error | line «line»: a rule names no operation | `common/src/shadow.rs` `rule` |
| pensive pancake | error | unexpected character '«…»' | `common/src/policy.rs` `tokenize` |
| pensive walrus | error | «path» is missing; «fix» / read «path»: «e» / «path» is version «v» and this helper writes version «wanted»; «fix» / «path» carries no version; «fix» | `helper/src/ops.rs` `check_installed_files` |
| perplexed caravel | usage error | --from= needs a path | `cli/src/args.rs` `parse_migrate` |
| perplexed cormorant | error | stage2: bad arguments | `helper/src/launch.rs` `parse_stage2_args` |
| perplexed kettle | usage error | «a» needs a profile name | `cli/src/args.rs` `read_options` |
| perplexed meerkat | error | stage2: bad arguments | `helper/src/launch.rs` `parse_stage2_args` |
| perplexed trombone | error | the policy includes "«name»", one of the user's, which sv2 replaces with its rules before it sends a policy | `common/src/policy.rs` `render_items` |
| perplexed zither | error | GitHub did not accept the token (HTTP «code»); check that it was copied whole and has not expired | `cli/src/credentials.rs` `parse_scopes` |
| persnickety alpaca | error | chdir /: «e» | `helper/src/launch.rs` `stage2` |
| persnickety cobbler | usage error | '«word»' is ambiguous: it could be «…» | `cli/src/args.rs` `resolve` |
| persnickety croquet | error | cannot read an ACL: «…» | `cli/src/repair.rs` `bytes` |
| petulant bellows | error | «…»: «e» | `cli/src/repair.rs` `target` |
| petulant cassowary | error | its account has an unexpected name | `cli/src/doctor.rs` `examine` |
| petulant cauldron | error | cannot run «SUDO»: «e» / cannot wait for «SUDO»: «e» | `cli/src/main.rs` `admin_told` |
| petulant mongoose | error | «kind» takes one of «…», not '«family»' | `common/src/policy.rs` `filter` |
| petulant puffin | error | «…»: «e» | `cli/src/policies.rs` `check_items` |
| phantom coatrack | error | profile '«profile»' has no «…» «path» to take out (a relative path is from the current directory); its «…» paths, from the top of its workspace: «kept» | `cli/src/settings.rs` `change_writes` |
| phantom drawbridge | error | «…» names the git directory «named»: «e» | `cli/src/shell.rs` `repo_dirs` |
| phantom periscope | error | no profile named '«p»', so nothing of it to watch; sv2 profile list lists yours | `cli/src/audit/show.rs` `watch` |
| phantom turnstile | error | no profile named '«p»', and no record of one; sv2 profile list lists yours | `cli/src/audit/show.rs` `recent` |
| placid bagpipe | error | internal error: entry vanished. | `helper/src/ops.rs` `remove_entry` |
| placid bumblebee | error | «…»: «e» | `cli/src/agent.rs` `open` |
| placid cuttlefish | error | «what» is installed with Homebrew, which is not installed (https://brew.sh) | `cli/src/main.rs` `browser_ready` |
| placid jackdaw | usage error | «a» takes its mode after '=': «a»=decline | `cli/src/args.rs` `read_options` |
| placid kettle | error | '«s»' is not a repository; write it as OWNER/REPO | `cli/src/credentials.rs` `parse` |
| placid radish | error | removal of profile '«profile»' did not finish; run: sv2 profile remove «profile» | `helper/src/ops.rs` `add_profile` |
| plucky flamingo | error | cannot run sandbox-exec: «e» | `cli/src/policies.rs` `load` |
| plucky kettle | error | «…» is a symbolic link | `cli/src/repair.rs` `target` |
| plucky snorkel | error | cannot run «SUDO»: «err» | `cli/src/main.rs` `run` |
| polite standoff | warning | the sandbox's branch '«branch»' was not updated to yours: «because». Your commits are there as host/«branch», for the agent to merge | `cli/src/sync.rs` `before` |
| pompous barnacle | error | the definition of «agent» has no install of its own ([install.guest]); run it without --native | `cli/src/main.rs` `run` |
| pompous camshaft | error | ready must be a line of plain text with «PORT» in it once | `cli/src/browser.rs` `parse` |
| pompous caravel | usage error | invalid profile name '«p»': use 1-16 characters from a-z and 0-9 | `cli/src/args.rs` `parse_migrate` |
| pompous crankshaft | usage error | invalid profile name '«profile»': use 1-16 characters from a-z and 0-9 | `cli/src/args.rs` `take_profile` |
| pompous lobster | error | includes go deeper than «MAX_INCLUDE_DEPTH» policies | `common/src/policy.rs` `expand_one` |
| pompous okapi | usage error | sv2 «command»: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse` |
| pompous sundial | usage error | invalid profile name '«p»': use 1-16 characters from a-z and 0-9 | `cli/src/args.rs` `parse_audit` |
| pompous umbrella | error | sshd does not read «…»: «shown» needs the line 'Include «SSHD_DROPIN_DIR»/*' before any other setting; add it and run the install again. | `helper/src/ops.rs` `check_sshd_reads_dropin` |
| porous umbrella | error | --write-scope=project cannot limit a session to one project when profile '«profile»' has «…»: the projects are in the sandbox home, which every session writes. Add --write-scope=workspace | `cli/src/main.rs` `run` |
| possessive bookend | error | «…» is there already: sv2 audit --save replaces a file only with --force | `cli/src/audit/denials.rs` `nothing_at` |
| prickly doormat | error | cannot read «…»: «e» | `cli/src/shell.rs` `repo_dirs` |
| prickly gondola | error | a group named «SSH_SELF_GROUP» already exists ('«real»') and was not created by sv2; refusing to use it. | `helper/src/ops.rs` `ensure_ssh_self_group` |
| prim abacus | error | «form» has more in it than it may: expected ) | `common/src/policy.rs` `close` |
| prim chinchilla | error | unsupported user name '«host_user»' | `cli/src/repair.rs` `run` |
| prim mandolin | usage error | unexpected '«…»' after the topic | `cli/src/args.rs` `parse_help` |
| prim okapi | error | cannot run «TAR» or the session: «e» | `cli/src/home.rs` `send` |
| prim quokka | error | «ACCEPT_KEY» takes «…», not '«word»' | `common/src/policy.rs` `accepts` |
| prim thimble | error | «file»: «e» | `cli/src/agent.rs` `read_script` |
| puzzled flugelhorn | error | «name» is not installed and Homebrew was not found. Install Homebrew (https://brew.sh)«…» | `cli/src/main.rs` `ensure_installed` |
| puzzled muffin | error | generated sudoers file is not valid: «…» | `helper/src/ops.rs` `validate_sudoers` |
| puzzled omelette | error | system_prompt needs one of flag or config | `cli/src/agent.rs` `parse` |
| puzzled parsnip | error | stage2: bad arguments | `helper/src/launch.rs` `parse_stage2_args` |
| puzzled seahorse | error | cannot parse it: «…» | `cli/src/browser.rs` `parse` |
| puzzled semaphore | error | git asked for '«line»', which «HELPER_NAME» does not know | `cli/src/repo.rs` `negotiate` |
| puzzled tollbooth | error | '«…»' is not a session ID: give the ID, or at least its first 4 characters, as sv2 audit lists them | `cli/src/audit/show.rs` `resolve_session` |
| puzzled weathervane | error | «…»: '«line»' is not a setting this sv2 knows; left out | `cli/src/settings.rs` `load_from` |
| quizzical aardvark | error | cannot run /usr/bin/pgrep: «e» | `cli/src/migrate.rs` `has_processes` |
| quizzical dirigible | error | «WORKSPACE_ROOT»: «e» (is sandvault2 installed?) | `cli/src/migrate.rs` `migrate` |
| quizzical gherkin | error | profile '«…»' has no sandbox account; create it with: sv2 profile add «…» | `cli/src/repair.rs` `run` |
| quizzical marmot | error | cannot replace «…» with the edited copy: «e». | `cli/src/policies.rs` `edit_inner` |
| quizzical tambourine | usage error | which shell? Name one of «…» | `cli/src/args.rs` `parse_completions` |
| quizzical turnip | error | Homebrew could not install «what» («status») | `cli/src/main.rs` `brew_install` |
| quizzical wheelbarrow | error | "«path»": a path may start with $HOME or $WORKSPACE, have $UID in it, and have no other $ | `common/src/policy.rs` `check_path` |
| rambling telegram | error | git sent a line that is too long | `cli/src/repo.rs` `read_line` |
| rambunctious basilisk | error | «…»: «e» | `cli/src/agent.rs` `create` |
| rambunctious dormouse | error | registry: missing header '«HEADER»' | `helper/src/registry.rs` `parse` |
| rambunctious teacup | error | mkdir «name»: «err» | `helper/src/sys.rs` `mkdir_at` |
| rambunctious walrus | usage error | «flag»= needs a value | `cli/src/args.rs` `split_equals` |
| raucous chandelier | error | invalid user name '«user»' | `helper/src/ops.rs` `check_allowable_user` |
| raucous flamingo | error | a string may not go on to the next line | `common/src/policy.rs` `tokenize` |
| raucous hourglass | error | «…» is on another volume than «WORKSPACE_ROOT». sv2 profile migrate moves files and never copies them; move the workspace to that volume first. | `cli/src/migrate.rs` `migrate` |
| raucous kumquat | error | cannot create «…»: «e» | `cli/src/report.rs` `open` |
| raucous mandolin | error | a form starts with include, allow or deny | `common/src/policy.rs` `form` |
| raucous pangolin | error | fchown: «e» | `helper/src/sys.rs` `fchown` |
| raucous wheelbarrow | error | name contains a NUL byte | `cli/src/repair.rs` `cstr` |
| reclusive badger | error | unexpected ACL entry: «line» | `cli/src/repair.rs` `inherited_acl_text` |
| reclusive blunderbuss | error | «…»: «e» | `cli/src/credentials.rs` `deploy_key` |
| reclusive doorknob | error | «file» is larger than «…» KB | `cli/src/agent.rs` `read_script` |
| reclusive dormouse | error | «…»: «e» | `cli/src/repair.rs` `new` |
| reclusive griffin | error | there is a «r» already; to change it: sv2 policy edit «r», or if sv2 policy new made it: sv2 policy new «r» --again | `cli/src/policies.rs` `new` |
| reclusive jackdaw | usage error | url takes no --owner or --no-browser: it only prints, and the owner is the repository's | `cli/src/args.rs` `parse_gh_token` |
| reclusive lamppost | error | cannot take ownership: «…» | `cli/src/repair.rs` `take_ownership` |
| reclusive pickle | error | a string may not contain a backslash | `common/src/policy.rs` `tokenize` |
| redundant inkpot | usage error | --save writes the JSON to FILE: give it without --json | `cli/src/args.rs` `parse_audit` |
| reluctant marionette | error | sandbox-exec does not run «SANDBOXED» under «what»: «err» | `cli/src/probe.rs` `start` |
| reluctant porter | error | could not move «…» of «total» | `cli/src/migrate.rs` `migrate` |
| restless badger | error | «…» is larger than a policy may be («…» KiB) | `cli/src/policies.rs` `read` |
| restless camshaft | error | inject_last needs a bypass_flag to place | `cli/src/agent.rs` `parse` |
| restless cauldron | error | unexpected ACL format | `cli/src/repair.rs` `inherited_acl_text` |
| restless croquet | error | «kind» takes one string in quotes | `common/src/policy.rs` `string_arg` |
| restless dumpling | error | no profile named '«profile»' | `helper/src/ops.rs` `profile_remove` |
| restless foghorn | error | cannot follow the system log with «LOG» stream: «e» | `cli/src/audit/show.rs` `watch` |
| restless lighthouse | error | cannot stat: «e» | `cli/src/repair.rs` `take_ownership` |
| restless mandolin | error | line «line»: («head» ...) is not a form this check can follow, so it cannot say which rules apply | `common/src/shadow.rs` `collect` |
| rickety jackdaw | error | env may set at most 16 variables | `cli/src/agent.rs` `parse` |
| rickety lobster | error | refusing to signal UID 0 | `helper/src/sys.rs` `kill_all_processes_of` |
| rickety lozenge | error | '«s»' does not name a policy or component: write «REF_FORMS» | `cli/src/policies.rs` `parse_ref` |
| rickety muffin | error | open «path»: «e» | `helper/src/sys.rs` `open_dir` |
| rickety scallop | error | registry line «lineno»: bad profile | `helper/src/registry.rs` `parse` |
| ruminating samovar | usage error | sv2 profile takes no «option»: write the profile after the verb, as in: sv2 profile «verb» «name» | `cli/src/args.rs` `check` |
| rumpled cobbler | error | registry line «lineno»: duplicate id | `helper/src/registry.rs` `parse` |
| rumpled flagon | error | «…»: «e» | `cli/src/migrate.rs` `open_source` |
| rumpled flugelhorn | error | cannot parse it: «…» | `cli/src/agent.rs` `parse` |
| rumpled griffin | error | SUDO_UID is not a number | `helper/src/main.rs` `caller_from_sudo` |
| rumpled harmonium | error | line «number» of a built-in has a deny that sv2 cannot tag | `common/src/policy.rs` `tag_denies` |
| rumpled harpsichord | error | the token has characters a token does not have; paste it again | `cli/src/credentials.rs` `check_token` |
| rumpled lamppost | error | --native does not apply to shell: there is nothing to install | `cli/src/main.rs` `run` |
| rumpled pocketwatch | error | fork: «…» | `helper/src/sys.rs` `kill_all_processes_of` |
| rumpled quartermaster | error | cannot replace «…» with the new text: «e». | `cli/src/policies.rs` `new_again` |
| rumpled unicycle | error | «…» is a symbolic link | `cli/src/repair.rs` `target` |
| rusty spigot | error | cannot run «git»: «e» | `cli/src/sync.rs` `find` |
| sassy aardvark | error | no_inject and inject_last must list plain subcommand names | `cli/src/agent.rs` `parse` |
| sassy bagpipe | error | a string is not closed with " | `common/src/policy.rs` `tokenize` |
| sassy gondola | usage error | an argument is not valid UTF-8 | `cli/src/args.rs` `parse` |
| sassy marionette | error | the path contains a NUL byte | `cli/src/migrate.rs` `open_source` |
| sassy parsnip | error | macOS still refuses to remove «home» «…» seconds after the account was deleted; run the removal again. | `helper/src/ops.rs` `rmdir_home` |
| sassy pelican | error | «r» was edited by hand after sv2 policy new made it, and --again would undo that; keep editing it with: sv2 policy edit «r» | `cli/src/policies.rs` `new_again` |
| sassy pretzel | usage error | sv2 policy: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse` |
| sassy wombat | error | the command must be an absolute path | `helper/src/launch.rs` `check_command` |
| scatterbrained dirigible | error | «noun» definition «…»: «file»: «e» | `cli/src/agent.rs` `open` |
| scatterbrained pickle | error | invalid user name '«user»' | `helper/src/ops.rs` `user_deny` |
| scatterbrained pocketwatch | error | «…»: «e» | `cli/src/agent.rs` `refuse_if_sandbox_writable_as` |
| scribbling heron | error | cannot write «…»: «e» | `cli/src/audit.rs` `write` |
| sentimental broom | error | nothing was removed: '«name»' has files that git does not keep, so they cannot be saved «…» Copy what you need: sv2 -p=«…» shell cat FILE > COPY Then add «…» to lose them. ~/«DISPOSABLE_FILE» can list names that never matter. | `cli/src/repos.rs` `stopped` |
| sheepish foghorn | error | unknown form '«head»': a policy holds only include, allow and deny | `common/src/policy.rs` `form` |
| sheepish saxophone | error | «path» exists and belongs to UID «…»; refusing to use it. | `helper/src/ops.rs` `ensure_workspace` |
| sheepish trombone | error | «path» is missing; «fix» / read «path»: «e» / «path» is version «v» and this helper writes version «wanted»; «fix» / «path» carries no version; «fix» | `helper/src/ops.rs` `check_profile_file` |
| sheepish turnip | error | «key» '«name»' must be the name of a .sh file in the definition's directory | `cli/src/browser.rs` `parse` |
| sheepish xylophone | error | a classic token is stored only when you agree to it on a terminal; run sv2 github token login --classic in one | `cli/src/credentials.rs` `install_token` |
| silent oracle | error | the sandbox did not answer about «operation»: «…» | `cli/src/probe.rs` `allows` |
| skittish census | error | /usr/bin/pgrep could not list processes («status»). | `cli/src/migrate.rs` `has_processes` |
| skittish ferret | error | cannot run sandbox-exec: «e» | `cli/src/probe.rs` `start` |
| skittish periscope | error | cannot search the log for '«…»' | `cli/src/audit/show.rs` `predicate` |
| sleepy badger | error | cannot create «…»: «e» | `cli/src/migrate.rs` `from_v1` |
| sleepy cormorant | error | «r» is built in and cannot be «verb»; to start a policy of your own from it: sv2 policy new NAME --from «r» | `cli/src/policies.rs` `refuse_builtin` |
| sleepy gondolier | usage error | «a» takes its setting after '=': «…» | `cli/src/args.rs` `read_options` |
| sleepy mandolin | error | your user name is not valid UTF-8 | `cli/src/repair.rs` `current_user` |
| sleepy porcupine | error | «typed»: a folder of yours has no $ in it | `cli/src/wizard.rs` `folder` |
| sleepy thimble | usage error | sv2 clipboard: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_clipboard` |
| sleepy walrus | error | «home» could not be emptied as «account»; remove its contents and run the removal again. | `helper/src/ops.rs` `remove_home` |
| sluggish basilisk | error | the operation «op» comes after a filter | `common/src/policy.rs` `rule` |
| sluggish chinchilla | error | the path must not contain '..' | `cli/src/migrate.rs` `source_path` |
| sluggish gumdrop | error | cannot run «SUDO»: «err» | `cli/src/main.rs` `run` |
| sluggish omelette | error | "«s»" does not name a policy or component: write «REF_FORMS», NAME being 1-32 characters from a-z, 0-9 and - | `common/src/policy.rs` `check_settable` |
| sluggish puffin | error | the installed helper does not match this sv2: «…» | `helper/src/main.rs` `run` |
| sluggish radish | error | «what» is not valid UTF-8 | `helper/src/main.rs` `one_arg` |
| smudged almanac | error | cannot read «…»: «e» | `cli/src/shell.rs` `repo_dirs` |
| smudged monocle | error | cannot read «…»: «e» | `cli/src/repos.rs` `disposable` |
| smudged postcard | error | cannot write «shown»: «e» | `cli/src/audit/denials.rs` `write` |
| smug abacus | error | registry line «lineno»: bad state | `helper/src/registry.rs` `parse` |
| smug buttonhook | error | «what» is not valid UTF-8 | `helper/src/main.rs` `utf8` |
| smug hornpipe | error | --days must be a number from 1 to 366 | `cli/src/main.rs` `token_days` |
| smug metronome | usage error | sv2 «command»: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_deploy_key` |
| smug platypus | error | «SSHD» -G failed («…») / «SSHD» -G failed («…»): «said» | `helper/src/ops.rs` `check_sshd_reads_dropin` |
| smug walrus | error | cannot find my own executable: «e» | `helper/src/ops.rs` `install_helper_binary` |
| smug wheelbarrow | error | cannot read an ACL: «…» | `cli/src/repair.rs` `text` |
| snazzy teapot | error | the definition of «r» brings no sandbox rules ([sandbox]), so there is nothing to include | `cli/src/policies.rs` `read` |
| sneezy cassowary | error | includes "«inc»", which sv2 does not have | `common/src/policy.rs` `expand_one` |
| sneezy kumquat | error | line «start»: a ( that is not closed | `common/src/shadow.rs` `read` |
| sneezy pocketwatch | error | there is a «to» already | `cli/src/policies.rs` `rename` |
| sneezy unicycle | error | the kept policy does not start with its name | `common/src/policy.rs` `parse` |
| solemn bagpipe | error | expected NAME [POLICY] | `helper/src/main.rs` `run` |
| solemn barnacle | error | «key» '«name»' must be the name of a .sh file in the definition's directory | `cli/src/agent.rs` `parse` |
| solemn figurine | error | cannot find your home directory | `cli/src/migrate.rs` `migrate` |
| solemn gazebo | error | cannot run /usr/bin/sandbox-exec: «err» | `helper/src/launch.rs` `stage2` |
| solemn lozenge | error | account «account» does not have UID «…» | `helper/src/launch.rs` `stage2` |
| solemn macaroon | error | cannot stat: «e» | `cli/src/repair.rs` `clear_set_id` |
| solemn muffin | error | «…» has an entry with a tab or a newline in its name | `cli/src/home.rs` `walk` |
| solemn seahorse | error | «user» is a sandbox account. | `helper/src/ops.rs` `check_allowable_user` |
| solitary turnstile | usage error | --session names one session: give it without -p or --last | `cli/src/args.rs` `parse_audit` |
| speechless gazebo | error | cannot read the answer: «e» | `cli/src/credentials.rs` `install_token` |
| sprightly narwhal | usage error | … | `cli/src/args.rs` `parse_host` |
| sprightly pancake | error | the sandbox could not read its clipboard («…», see above); your clipboard was not changed | `cli/src/clipboard.rs` `copy` |
| sprightly puffin | error | «shown» exists and is not a root-owned directory; refusing to use it | `helper/src/sys.rs` `ensure_root_dir_at` |
| sprightly seahorse | usage error | unknown option '«r»' | `cli/src/args.rs` `parse_gh_token` |
| squeamish colander | error | gh auth logout failed in the sandbox | `cli/src/credentials.rs` `gh_token` |
| squeamish flugelhorn | error | «r» is a name sv2 keeps for its own; yours have no sv2/: «…» | `cli/src/policies.rs` `new` |
| squeamish hornpipe | error | create «…»: «e» | `helper/src/ops.rs` `install_steps` |
| squeamish inkwell | error | unsupported user name '«user»' | `cli/src/migrate.rs` `migrate` |
| squeamish marionette | error | gh in the sandbox did not accept the token (see above) | `cli/src/credentials.rs` `gh_token` |
| squeamish snorkel | error | there is a «r» already | `cli/src/policies.rs` `new` |
| squeamish teacup | error | not uninstalled: these sandbox profiles exist, and uninstalling deletes their accounts and sandbox homes for good: «…» Remove them first (each user: sv2 profile remove NAME), or remove everything with: sv2 uninstall --all-profiles | `helper/src/ops.rs` `profiles_in_the_way` |
| squinting abacus | error | the sandbox could not compare it with its «…» («status»). | `cli/src/home.rs` `prune_from` |
| stale gazpacho | warning | «…» | `cli/src/main.rs` `run` |
| stalled phonograph | error | cannot record this session's denials: «e» | `cli/src/audit/recorder.rs` `started` |
| startled aardvark | error | «…»: «e» | `cli/src/agent.rs` `create` |
| startled buttonhook | error | cannot wait for «program»: «e» | `helper/src/sys.rs` `run_command_timed` |
| startled doorknob | error | «…»: «e» | `cli/src/agent.rs` `create` |
| startled lozenge | error | summary must be text of at most «MAX_SUMMARY» bytes, in lines of at most «SUMMARY_WIDTH» characters, with no tabs or other control characters | `cli/src/agent.rs` `check_summary` |
| startled okapi | error | binary '«s»' must start with ~/, {brew}/ or / | `cli/src/agent.rs` `parse_candidate` |
| startled omelette | error | an account or group named «account» exists but is not in the registry; refusing to adopt it. | `helper/src/ops.rs` `add_profile` |
| startled pelican | error | «…»: «e» | `cli/src/policies.rs` `open` |
| startled pretzel | error | the sandbox file of profile '«profile»' was not rendered from the policy kept for it; run: sv2 profile set «profile» --policy «name» | `helper/src/ops.rs` `policy_matches` |
| startled spatula | error | «SSHD» -G failed («…») / «SSHD» -G failed («…»): «said» | `helper/src/ops.rs` `find_ssh_ports` |
| startled tortoise | error | the path must not contain '..' | `cli/src/repair.rs` `resolve` |
| stoic cauldron | error | waitpid: «…» | `helper/src/sys.rs` `kill_all_processes_of` |
| stoic figurine | error | «DEFAULT_POLICY» asks «key», which this sv2 does not know | `cli/src/wizard.rs` `render` |
| stoic pickle | error | registry: id «…» is not below next-id «…» | `helper/src/registry.rs` `parse` |
| stoic radish | error | «…»: «e» | `cli/src/policies.rs` `write_new` |
| stranded ferryman | error | This directory ('«…»') is not in the workspace of profile '«profile»'. Because «who» --write-scope=project sv2 must start there cd «…» then run sv2 again, or add --write-scope=workspace to write the whole workspace | `cli/src/shell.rs` `start` |
| stranded tapir | error | uv, with which a session installs iosef, is installed with Homebrew, which is not installed (https://brew.sh); so iosef cannot be installed in the sandbox home, and a session without it cannot tap or read the simulator's screen | `cli/src/main.rs` `uv_ready` |
| stray compass | error | the session's directories to write are not all in the workspace of profile '«profile»' («…») | `cli/src/policies/replay.rs` `judge` |
| stubborn bookend | error | «…» is there already: sv2 audit --save replaces a file only with --force | `cli/src/audit/denials.rs` `write` |
| stubborn burrow | error | stopped before moving anything: «these» not belong to you or sandvault 1's sandbox | `cli/src/migrate.rs` `migrate` |
| stubborn satchel | error | the sandbox could not unpack it into its «…» («status»). | `cli/src/home.rs` `copy` |
| sulky stagehand | error | the sandbox could not get its copy of this repository ready | `cli/src/sync.rs` `not_ready` |
| sulky tuningfork | error | cannot run sandbox-exec: «e» | `cli/src/audit/recorder.rs` `probe` |
| sullen colander | error | «SSHD_DROPIN_DIR» is not a root-only directory. | `helper/src/ops.rs` `install_sshd_dropin` |
| sullen dormouse | error | no workspace for profile '«profile»'; create it with: sv2 profile add «profile» | `cli/src/repair.rs` `open_workspace` |
| sullen griffin | error | unexpected ACL entry: «line» | `cli/src/repair.rs` `inherited_acl_text` |
| tactful walrus | error | rules '«name»' must be the name of a .sb file in the definition's directory | `cli/src/agent.rs` `read` |
| tangled clothesline | error | cannot write «…»: «e» | `cli/src/settings.rs` `save_in` |
| tangled kazoo | error | line «number» of a built-in has a deny that does not start its line, which would not be tagged | `common/src/policy.rs` `tag_denies` |
| tangled spelunker | error | /usr/bin/find could not look through the source («status»). | `cli/src/migrate.rs` `foreign_directories` |
| tardy ferret | error | «path»: «e» | `cli/src/repair.rs` `open_workspace` |
| tardy hourglass | usage error | a time, such as 30m, 2h or 7d | `cli/src/args.rs` `parse_audit` |
| tardy lamplighter | error | «LOG» stream did not «what» within «…» seconds | `cli/src/audit/recorder.rs` `ready` |
| tattered almanac | error | cannot read «…»: «e» | `cli/src/audit/store.rs` `load` |
| tenacious barnacle | error | '«name»' was not removed from the sandbox | `cli/src/repos.rs` `remove` |
| testy alpaca | error | «WORKSPACE_ROOT»: «e» (is sandvault2 installed?) | `cli/src/repair.rs` `open_workspace` |
| testy kettle | error | '«p»' is not a plain Homebrew package name | `cli/src/agent.rs` `parse` |
| testy macaroon | usage error | sv2 repair: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_repair` |
| testy platypus | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `edit_inner` |
| testy umbrella | error | no token was entered | `cli/src/credentials.rs` `check_token` |
| tetchy lamplighter | usage error | unexpected '«v»' after the topic | `cli/src/args.rs` `parse_help` |
| timid bellows | error | «…»: «e» | `cli/src/migrate.rs` `open_source` |
| timid lamplighter | error | cannot read «shown»: «e» | `cli/src/audit/denials.rs` `read` |
| timid locket | usage error | unknown pbcopy mode '«mode»': the only one is decline | `cli/src/args.rs` `read_options` |
| timid mongoose | error | /Users/«account» exists and belongs to UID «…»; refusing to use it. | `helper/src/ops.rs` `ensure_home` |
| timid pangolin | error | expected NAME POLICY | `helper/src/main.rs` `run` |
| timid umbrella | error | cannot find the current directory | `cli/src/migrate.rs` `source_path` |
| tipsy bandicoot | error | «…»: «e» | `cli/src/home.rs` `walk` |
| tipsy muffin | error | clipboard «w»: the answer is none, to-host or both-ways | `cli/src/wizard.rs` `read_back` |
| tipsy sprocket | error | «reference» is a component, not a policy: a profile with it alone could not run anything. Give the profile a policy («…»), or include «reference» in one of your own | `common/src/policy.rs` `check_settable` |
| tonguetied usher | error | the sandbox of profile '«…»' did not list its repositories | `cli/src/repos.rs` `names` |
| tottering samovar | warning | kept «path»: removing the profile left «left» in it | `helper/src/ops.rs` `report_kept_user_dirs` |
| tousled compass | error | no profile named '«profile»'; run: sv2 profile add «profile» | `helper/src/launch.rs` `stage1` |
| tousled ottoman | error | cannot run «…»: «e» | `cli/src/main.rs` `ensure_installed` |
| tousled wheelbarrow | error | it is written for schema «…», and this sv2 reads schema «SCHEMA» | `cli/src/agent.rs` `parse` |
| trespassing gooseberry | error | «what»: «…». Name a path in «workspace»«hint» | `cli/src/shell.rs` `start` |
| truant lantern | error | Homebrew ran, but «what» is still not at «…». | `cli/src/main.rs` `browser_ready` |
| truant metronome | usage error | sv2 run takes only «…»: the recorder is on unless the profile keeps it off, which sv2 profile set PROFILE «a» undoes | `cli/src/args.rs` `read_options` |
| twitchy gazebo | error | «…»: «e» | `cli/src/policies.rs` `remove` |
| twitchy hedgehog | error | «…»: «e» | `cli/src/home.rs` `source` |
| twitchy nutmeg | error | sudo did not end cleanly: «e» | `cli/src/clipboard.rs` `paste` |
| twitchy pickle | error | registry line «lineno»: unrecognized record | `helper/src/registry.rs` `parse` |
| twitchy semaphore | error | a caveat may not have control characters | `common/src/policy.rs` `caveats_in` |
| twitchy weasel | error | a modifier such as (with no-sandbox) is not part of a policy | `common/src/policy.rs` `filter` |
| twitchy wombat | error | «kind» needs a name | `common/src/policy.rs` `filter` |
| unclaimed haversack | error | «…» does not belong to you (UID «…»). If it is your sandvault 1 workspace, run 'sv --fix-permissions' first. | `cli/src/migrate.rs` `open_source` |
| unflappable gumdrop | error | sv2-helper is run by sv2; see: sv2 --help | `helper/src/main.rs` `run` |
| unflappable mandolin | error | user/ was not looked at: «e» | `cli/src/migrate.rs` `from_v1` |
| unflappable ocelot | error | '«name»' cannot be the name of a «…»: use a-z, 0-9 and '-', starting with a letter or digit | `cli/src/agent.rs` `create` |
| unflappable snorkel | error | «…»: «e» | `cli/src/policies.rs` `ensure_dir` |
| unmoored astrolabe | error | «flag» «given»: cannot tell which directory sv2 was started in, to find the path from; give it in full | `cli/src/settings.rs` `change_writes` |
| unmoored gondola | error | «what»: «resolved» is not in a git repository (no .git in it or a directory above it in the workspace). Name a directory of a repository, or use --write-dir «shown»«hint» | `cli/src/shell.rs` `start` |
| unplugged telephone | error | cannot add the git remote '«remote»': «why» | `cli/src/sync.rs` `add_remote` |
| unrequited photocopier | error | '«name»' was not cloned: «why» | `cli/src/repos.rs` `clone` |
| unruly barnacle | error | registry line «lineno»: bad host user | `helper/src/registry.rs` `parse` |
| unruly blunderbuss | error | cannot clear set-ID bits: «…» | `cli/src/repair.rs` `take_ownership` |
| unruly bumblebee | error | «…» already exists; edit it, or remove it first | `cli/src/agent.rs` `create` |
| unruly dirigible | error | cannot read the answer: «e» | `cli/src/migrate.rs` `stop_v1` |
| unruly dormouse | error | cannot read the token: «e» | `cli/src/credentials.rs` `gh_token` |
| unruly ocelot | error | root cannot be a sandvault user. | `helper/src/ops.rs` `check_allowable_user` |
| unruly snorkel | error | «…» is your home directory or holds it, not a sandvault 1 workspace. «…» | `cli/src/migrate.rs` `migrate` |
| unruly squid | error | «ws_path»: «e» | `cli/src/repair.rs` `open_workspace` |
| unsinkable gosling | error | processes of UID «id» are still running after «…» seconds of being killed; run the removal again. | `helper/src/ops.rs` `kill_sandbox_processes` |
| untagged parcel | error | session «id» started before sv2 tagged denials, so sv2 audit cannot find them; start the session again | `cli/src/audit/show.rs` `untagged_error` |
| vacant gazebo | error | no profile named '«name»'; create it with: sv2 profile add «name» | `cli/src/main.rs` `profile_settings` |
| vagabond pinwheel | usage error | «option» is not an option of sv2 «command» | `cli/src/args.rs` `check` |
| vanished bellhop | error | cannot use profile '«profile»': see sv2 profile list, or sv2 doctor | `cli/src/main.rs` `repo_command` |
| vanished doorbell | error | no session starts with «id»; sv2 audit lists the recent ones | `cli/src/audit/show.rs` `resolve_session` |
| vanishing parsnip | error | Homebrew ran, but «name» is still not at «…». | `cli/src/main.rs` `ensure_installed` |
| vanishing porthole | error | «…»: «e» | `cli/src/shell.rs` `repo_dirs` |
| velvet drawbridge | error | sv2 audit reads the system log, which macOS lets only administrators read: run it as a user in the admin group, or ask an administrator to | `cli/src/audit/show.rs` `can_audit` |
| verbose crankshaft | error | cannot run sudo: «e» | `cli/src/clipboard.rs` `paste` |
| verbose gazebo | error | the caveat is «…» bytes, and one may be at most «MAX_CAVEAT_BYTES»; split it over two «CAVEAT_KEY» lines | `common/src/policy.rs` `caveats_in` |
| verbose mongoose | error | who am I? | `cli/src/policies.rs` `vars_for` |
| verbose muffin | error | unexpected line from sv2-helper: «line» | `cli/src/main.rs` `parse_profile_list` |
| verbose narwhal | error | no profile named '«profile»'; run: sv2 profile add «profile» | `helper/src/ops.rs` `active_entry` |
| verbose sprocket | error | a policy may be at most «…» KiB | `cli/src/policies.rs` `edit_inner` |
| wandering almanac | error | cannot find your home directory | `cli/src/audit/show.rs` `open` |
| wandering heron | error | This directory ('«…»') is in a git repository, part of which ('«…»') is not in the workspace of profile '«profile»'. Because «who» --write-scope=project sv2 writes the git repository it starts in, which must be in the workspace: move the repository's git directory into the workspace, or add --write-scope=workspace to write the whole workspace | `cli/src/shell.rs` `start` |
| wandering lectern | error | cannot rename «…»: «e». | `cli/src/policies.rs` `rename` |
| wandering signpost | error | cannot let a session write '«dir»': it is not a directory in the workspace «workspace» | `helper/src/launch.rs` `check_writes` |
| wandering teapot | error | «…» leads to «…», which is not in your home directory; keep the files themselves in your home. | `cli/src/home.rs` `source` |
| wary aardvark | usage error | --days must be a number from 1 to 366 | `cli/src/args.rs` `parse_gh_token` |
| wary crankshaft | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `remove` |
| wary lobster | error | rendered sandbox profile did not load within «…» seconds. | `helper/src/ops.rs` `validate_sandbox_profile` |
| wary pickle | error | sv2-helper is run by sv2; see: sv2 --help | `helper/src/main.rs` `run` |
| wayward rucksack | error | «…» is the home of the sandvault 1 sandbox account «account», not a workspace. Its workspace is «…»: give that with --from. | `cli/src/migrate.rs` `source_path` |
| wayward signpost | error | «flag» «given»: «…» is not in the workspace of profile '«profile»' («workspace»), and a session writes only in its workspace. Name a path in it | `cli/src/settings.rs` `change_writes` |
| wayward sundial | usage error | a profile name | `cli/src/args.rs` `parse_audit` |
| wheezy bellows | error | «what»: cannot run «…»: «e» | `cli/src/sync.rs` `run` |
| whimsical abacus | error | «record» exists with «attr» '«v»', expected «id»; refusing to modify it | `helper/src/ds.rs` `ensure_record_with_id` |
| whimsical anvil | error | the system rejected an ACL: «…» | `cli/src/repair.rs` `from_text` |
| whimsical clarinet | error | cannot run «TAR»: «e» | `cli/src/home.rs` `send` |
| whimsical ferret | error | sandvault2 is not installed; an admin must run: sv2 install | `cli/src/main.rs` `check_installed` |
| whimsical figurine | error | the definition of «agent» names no place for it that exists on this Mac | `cli/src/main.rs` `run` |
| whimsical gondola | error | «…» is not inside one of your workspaces («WORKSPACE_ROOT»/«host_user»/PROFILE) | `cli/src/repair.rs` `resolve` |
| whimsical kumquat | error | «word» names no operation | `common/src/policy.rs` `rule` |
| whimsical periscope | error | the sandbox could not make the key (see above) | `cli/src/credentials.rs` `deploy_key` |
| wilted bouquet | error | cannot run «…»: «e» | `cli/src/sync.rs` `step` |
| wistful abacus | error | could not read your clipboard («…», see above). | `cli/src/clipboard.rs` `paste` |
| wistful chandelier | error | cannot find your home directory | `cli/src/policies.rs` `ensure_dir` |
| wistful chronicler | usage error | unknown audit setting '«mode»': the only one is «…» | `cli/src/args.rs` `read_options` |
| wistful cuttlefish | error | «r» is in use: «…». Change «…» first. | `cli/src/policies.rs` `in_use` |
| wistful flamingo | usage error | no help for '«word»' | `cli/src/args.rs` `parse_help` |
| wistful meerkat | error | registry line «lineno»: host uid equals sandbox id | `helper/src/registry.rs` `parse` |
| wistful nutmeg | usage error | an argument is not valid UTF-8 | `cli/src/args.rs` `parse` |
| wistful pinwheel | error | fdopendir: «…» | `helper/src/sys.rs` `names_in` |
| wistful platypus | error | line «start»: a string is not closed with " | `common/src/shadow.rs` `quoted` |
| wistful puffin | error | «…» includes itself | `common/src/policy.rs` `render_items` |
| wistful quokka | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `rename` |
| wistful stenographer | error | «…»: «e» | `cli/src/policies/replay.rs` `judge` |
| wobbly bandicoot | error | cannot read the directory: «e» | `cli/src/repair.rs` `list` |
| wobbly basilisk | error | invalid profile name '«profile»': use 1-16 characters from a-z and 0-9 | `helper/src/ops.rs` `add_profile` |
| wobbly cabbage | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `edit_inner` |
| wobbly gherkin | error | the policy is larger than «…» KiB. | `helper/src/ops.rs` `read_policy_from_stdin` |
| wobbly pickle | error | read «path»: «e» | `helper/src/ops.rs` `check_profile_file` |
| wobbly theodolite | usage error | … | `cli/src/args.rs` `read_options` |
| woebegone canoe | error | «…» is not a directory | `cli/src/migrate.rs` `open_source` |
| woebegone jackdaw | error | sv2 has no «what» «r»; see: sv2 policy list / you have no «what» «r» («…»); sv2's is «builtin_ref» / you have no «what» «r» («…»); see: sv2 policy list | `cli/src/policies.rs` `new_again` |
| woebegone macaroon | error | your clipboard holds a password (marked concealed by a password manager); not pasted. To paste it anyway: sv2 clipboard paste --force | `cli/src/clipboard.rs` `paste` |
| woebegone nutmeg | usage error | sv2 «command»: needs a subcommand, an unknown subcommand, or wrong arguments | `cli/src/args.rs` `parse_migrate` |
| worried hornpipe | error | dscl -read «record» «attr»: «…» | `helper/src/ds.rs` `read_attr` |
| worried rutabaga | error | my executable has no directory | `cli/src/main.rs` `bundled_helper` |
| worried umbrella | error | «path» is not a root-owned, protected directory | `cli/src/repair.rs` `open_workspace` |
| zealous armadillo | error | «path» is larger than a policy may be. | `helper/src/ops.rs` `read_kept_policy` |
| zealous macaroon | error | ACL text contains a NUL byte | `cli/src/repair.rs` `from_text` |
| zealous trombone | error | could not remove «name» (by UUID) from the «group» group | `helper/src/ds.rs` `purge_member` |
