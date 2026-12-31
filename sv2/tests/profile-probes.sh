# shellcheck shell=bash
# Probes of the sandbox profile: what a session must be able to do, and what
# it must not. Run inside a sandbox, as text:
#
#   /bin/bash -c "$(cat profile-probes.sh)"
#
# with HOME, TMPDIR and SV_WORKSPACE set as a session has them. It is run
# two ways: in a real session by tests/integration, and by a unit test of the
# helper (profile_probes) under sandbox-exec as the current user, which needs
# no root and is how the profile is worked on.
#
# Every allow rule in the built-in components (crates/common/src/components)
# names the probe here that fails without it. A rule no probe needs is
# removed (review-guidelines §3).
#
# One line per probe:
#   ok NAME          as wanted
#   FAIL NAME: why   not as wanted
#   skip NAME: why   the tool is not on this Mac
#
# Some probes use the network: reaching it, and trusting what answers, is
# what they test.
# shellcheck disable=SC2016 # each probe is text for the shell that runs it
WS="${SV_WORKSPACE:?}"
T="$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/sv2-probe.XXXXXX")" || { echo "FAIL mktemp: cannot make a scratch directory in ${TMPDIR:-/tmp}"; exit 0; }
PATH="/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"; export PATH
# allowed NAME CMD...: CMD must succeed.
# No probe runs longer than this: a denied service can make a tool wait
# rather than fail. (alarm survives exec.)
# A probe the alarm ends exits 142 (SIGALRM) and has often said nothing, so
# its failure says that it timed out.
LIMIT=40
BOUNDED=(/usr/bin/perl -e 'alarm shift; exec @ARGV' "$LIMIT")
allowed() { local name="$1" out st; shift; out="$("${BOUNDED[@]}" "$@" 2>&1)" && st=0 || st=$?; if [[ $st -eq 0 ]]; then echo "ok $name"; else echo "FAIL $name: $([[ $st -eq 142 ]] && echo "timed out after ${LIMIT}s: ")$(printf '%s' "$out" | /usr/bin/tr '\n' ' ' | /usr/bin/cut -c1-500)"; fi; }
# denied NAME CMD...: CMD must fail.
denied() { local name="$1" out; shift; if out="$("${BOUNDED[@]}" "$@" 2>&1)"; then echo "FAIL $name: it worked: $(printf '%s' "$out" | /usr/bin/tr '\n' ' ' | /usr/bin/cut -c1-120)"; else echo "ok $name"; fi; }
have() { command -v "$1" >/dev/null 2>&1 || { echo "skip $2: no $1"; return 1; }; }

# --- files
allowed "write in the home" /bin/sh -c 'echo x > "$HOME/.sv2-probe" && rm "$HOME/.sv2-probe"'
allowed "write in the workspace" /bin/sh -c "echo x > '$WS/.sv2-probe' && rm '$WS/.sv2-probe'"
allowed "write in TMPDIR" /bin/sh -c "echo x > '$T/f'"
allowed "write in /tmp" /bin/sh -c 'f=/tmp/sv2-probe.$$; echo x > $f && rm $f'
allowed "read system files" /bin/sh -c 'cat /etc/hosts /usr/share/zoneinfo/UTC >/dev/null && ls /System/Library >/dev/null'
allowed "/dev/null, /dev/urandom, /dev/tty names" /bin/sh -c 'echo x > /dev/null && head -c 8 /dev/urandom >/dev/null'
allowed "/dev/stdout, /dev/stderr, /dev/fd" /bin/sh -c 'echo x > /dev/stdout && echo x > /dev/stderr && echo x > /dev/fd/1'
# Devices open to every user for writing, which only the sandbox keeps a
# session from. Only a refusal by the sandbox (EPERM) counts: a device the
# Mac does not have, or whose permissions refuse, tests nothing.
CONSOLES='import errno, os, sys
opened, refused = [], 0
for device in sys.argv[1:]:
    try:
        os.close(os.open(device, os.O_WRONLY | os.O_NONBLOCK | os.O_NOCTTY))
        opened.append(device)
    except OSError as e:
        refused += e.errno == errno.EPERM
if opened:
    sys.exit("opened for writing: " + ", ".join(opened))
if not refused:
    sys.exit("none of them was refused by the sandbox: nothing was tested")'
allowed "console devices refused for writing" /usr/bin/python3 -c "$CONSOLES" /dev/console /dev/cu.debug-console /dev/tty.debug-console /dev/aes_0 /dev/nfsclnt /dev/autofs_nowait
denied "write outside (/usr/local, /etc, /Library)" /bin/sh -c 'touch /usr/local/sv2-probe || touch /etc/sv2-probe || touch /Library/sv2-probe'
denied "read inside another home" /bin/sh -c 'for d in /Users/*/; do case "$d" in "$HOME/"|/Users/sandvault/) continue;; esac; ls "$d" 2>/dev/null | grep -q . && exit 0; done; exit 1'
denied "read /Library/Keychains" /bin/sh -c 'ls /Library/Keychains | grep -q login'
denied "read /Volumes" /bin/sh -c 'ls /Volumes/* 2>/dev/null | grep -q .'
denied "read a raw disk" /bin/sh -c 'head -c 1 /dev/rdisk0'
# Opened for reading or for writing, refused by the sandbox (EPERM) and not
# only by the devices' permissions (EACCES), which is all that refused
# writes in sv1 (#435).
RAW_DEVICES='import errno, os, sys
how = sys.argv[1]
flags = {"reading": os.O_RDONLY, "writing": os.O_WRONLY}[how]
for device in sys.argv[2:]:
    try:
        os.close(os.open(device, flags | os.O_NONBLOCK | os.O_NOCTTY))
        sys.exit(device + " opened for " + how)
    except OSError as e:
        if e.errno != errno.EPERM:
            sys.exit(device + ": " + os.strerror(e.errno) + ", not refused by the sandbox")'
allowed "raw disks and bpf refused for reading" /usr/bin/python3 -I -c "$RAW_DEVICES" reading /dev/bpf0 /dev/rdisk0 /dev/disk0
allowed "raw disks and bpf refused for writing" /usr/bin/python3 -I -c "$RAW_DEVICES" writing /dev/bpf0 /dev/rdisk0 /dev/disk0
# Their metadata is not refused: ttyname(), which zsh calls when it starts
# on a terminal, stats each /dev entry until it finds the terminal.
allowed "stat raw disks and bpf" /usr/bin/stat /dev/disk0 /dev/rdisk0 /dev/bpf0
# Orca's port scanner keeps its lock files in /private/var/tmp/orca-port-scan-UID,
# as Orca makes them (src/main/ports/darwin-port-scan-lock.ts): the
# directory 0700, then a file opened with O_EXLOCK. Only under a policy with
# agent/orca (SV_PROBE_ORCA is 1), and only this account's
# directory. What it made it removes; a directory it found (Orca's own,
# when this account runs Orca) it leaves.
ORCA_LOCK='import fcntl, os
d = "/private/var/tmp/orca-port-scan-%d" % os.getuid()
made = False
try:
    os.mkdir(d, 0o700)
    made = True
except FileExistsError:
    pass
f = "%s/sv2-probe-%d" % (d, os.getpid())
fd = os.open(f, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_EXLOCK, 0o600)
try:
    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
finally:
    os.close(fd)
    os.unlink(f)
    if made:
        try:
            os.rmdir(d)
        except OSError:
            pass'
# Each UID's directory made, or a file made in it when it is there: only a
# refusal by the sandbox (EPERM) counts. Another account's directory that
# is there refuses by its permissions, which tests nothing.
ORCA_REFUSED='import errno, os, sys
tested = 0
for uid in sys.argv[1:]:
    d = "/private/var/tmp/orca-port-scan-" + uid
    try:
        os.mkdir(d, 0o700)
    except OSError as e:
        if e.errno == errno.EPERM:
            tested += 1
            continue
        if e.errno != errno.EEXIST:
            sys.exit(d + ": " + os.strerror(e.errno) + ", not refused by the sandbox")
        f = d + "/sv2-probe-%d" % os.getpid()
        try:
            os.close(os.open(f, os.O_CREAT | os.O_EXCL | os.O_WRONLY | os.O_NOFOLLOW, 0o600))
        except OSError as e:
            tested += e.errno == errno.EPERM
            continue
        os.unlink(f)
        sys.exit("made a file in " + d)
    os.rmdir(d)
    sys.exit("made " + d)
if not tested:
    sys.exit("none of them was refused by the sandbox: nothing was tested")'
ORCA_UID="$(/usr/bin/id -u)"
if [[ "${SV_PROBE_ORCA:-0}" == "1" ]]; then
    allowed "make and lock files in this account's Orca port scan directory (orca)" /usr/bin/python3 -I -c "$ORCA_LOCK"
    # 501 is the first account a Mac makes, most often the host user's.
    ORCA_OTHERS=("$((ORCA_UID + 1))" 0)
    [[ "$ORCA_UID" == 501 ]] || ORCA_OTHERS+=(501)
    allowed "another account's Orca port scan directory is refused (orca)" /usr/bin/python3 -I -c "$ORCA_REFUSED" "${ORCA_OTHERS[@]}"
else
    allowed "Orca's port scan directory is refused without the rules of agent/orca" /usr/bin/python3 -I -c "$ORCA_REFUSED" "$ORCA_UID"
fi

# --- processes and identity
allowed "fork and exec, pipes" /bin/sh -c 'echo a | tr a b | grep -q b'
allowed "id shows names" /bin/sh -c 'test "$(id -un)" != "$(id -u)" && id -gn >/dev/null'
# Listing processes with ps, pgrep and pkill: only under a policy with
# sv2/component/process-list (SV_PROBE_PROCESS_LIST is 1), since they show
# the arguments of every user's processes.
if [[ "${SV_PROBE_PROCESS_LIST:-0}" == "1" ]]; then
    allowed "ps shows this process (process-list)" /bin/sh -c '/bin/ps -o pid= -p $$ | grep -q .'
    # launchd is always there, and is not this user's: the list is the whole
    # Mac's, as ps shows it. -a: it is an ancestor of pgrep, and pgrep leaves
    # its own ancestors out unless asked.
    allowed "pgrep lists processes (process-list)" /usr/bin/pgrep -a -x launchd
    # wait gives the status of the sleep: not 0 when pkill ended it.
    allowed "pkill ends a child (process-list)" /bin/sh -c '/bin/sleep 30 & /usr/bin/pkill -P $$ -x sleep && ! wait $!'
else
    # Of itself, which any user may see: refused is the program, not the answer.
    denied "ps is refused" /bin/sh -c '/bin/ps -o pid= -p $$ | grep -q .'
    denied "pgrep is refused" /usr/bin/pgrep -a -x launchd
    # The sleep outlives a pkill that is refused; kill ends it either way.
    denied "pkill is refused" /bin/sh -c '/bin/sleep 30 & /usr/bin/pkill -P $$ -x sleep; st=$?; /bin/kill $! 2>/dev/null; exit $st'
fi
# nice exits with the command's status either way; what it could not do is
# only in what it prints.
allowed "lower own priority" /bin/sh -c 'out="$(/usr/bin/nice -n 5 /usr/bin/true 2>&1)"; echo "$out"; test -z "$out"'
allowed "signals to own processes" /bin/sh -c 'sleep 30 & p=$!; kill $p && ! wait $p'
allowed "sysctl reads" /bin/sh -c 'sysctl -n hw.ncpu kern.ostype >/dev/null'
allowed "date, hostname, uname" /bin/sh -c 'date >/dev/null && uname -a >/dev/null'
allowed "zsh login shell" /bin/zsh -lc 'print -r -- ok'
allowed "open a pty" /usr/bin/python3 -c 'import pty, os; m, s = pty.openpty(); os.write(s, b"x"); os.ttyname(s)'
# ON_PTY CODE: runs CODE in a child whose controlling terminal is a new
# pty, as a session's is; what the child prints arrives on the pty. The child
# waits until that is read (tcdrain): macOS drops what is still unread a
# moment after the last close, and on a busy Mac the parent can be that late.
ON_PTY='import os, pty, sys, termios
pid, fd = pty.fork()
if pid == 0:
    try:
        exec(sys.argv[1])
        os.write(1, b"\nsv2-probe-done\n")
    except BaseException as e:
        os.write(1, ("\n" + repr(e) + "\n").encode())
    termios.tcdrain(1)
    os._exit(0)
out = b""
while True:
    try:
        chunk = os.read(fd, 4096)
    except OSError:
        break
    if not chunk:
        break
    out += chunk
os.waitpid(pid, 0)
if b"sv2-probe-done" not in out:
    sys.exit(out.decode(errors="replace").strip())'
# What an agent's interface does with its terminal: raw mode, and the
# window size, set and read back.
allowed "terminal: raw mode and window size (pty)" /usr/bin/python3 -c "$ON_PTY" 'import fcntl, struct, termios, tty
tty.setraw(0)
assert not termios.tcgetattr(0)[3] & termios.ICANON, "still in canonical mode"
fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 41, 101, 0, 0))
size = struct.unpack("HHHH", fcntl.ioctl(0, termios.TIOCGWINSZ, bytes(8)))[:2]
assert size == (41, 101), "window size %r" % (size,)'
# ssh asks for a password there (echo off, then back on), and editors open
# it and read its window size.
allowed "write to the controlling terminal (/dev/tty)" /usr/bin/python3 -c "$ON_PTY" 'import fcntl, termios
t = os.open("/dev/tty", os.O_RDWR)
mode = termios.tcgetattr(t)
quiet = list(mode); quiet[3] &= ~termios.ECHO
termios.tcsetattr(t, termios.TCSANOW, quiet)
assert not termios.tcgetattr(t)[3] & termios.ECHO, "echo still on"
termios.tcsetattr(t, termios.TCSANOW, mode)
fcntl.ioctl(t, termios.TIOCGWINSZ, bytes(8))
os.write(t, b"sv2-probe ")'
allowed "shared memory and semaphores (python)" /usr/bin/python3 -c 'import multiprocessing as m; l=m.Lock(); q=m.Queue(); q.put(1); assert q.get()==1'
allowed "mktemp, mkfifo, sockets in TMPDIR" /usr/bin/python3 -c "import socket,os; s=socket.socket(socket.AF_UNIX); s.bind('$T/s'); os.mkfifo('$T/fifo')"
# A Unix socket of the session's own: bound, listened on, connected to and
# removed.
UNIX_PAIR='import socket, sys, os
p = sys.argv[1]
try:
    s = socket.socket(socket.AF_UNIX); s.bind(p); s.listen(1)
    socket.socket(socket.AF_UNIX).connect(p); s.accept()
finally:
    if os.path.exists(p): os.unlink(p)'
allowed "Unix socket in the home" /usr/bin/python3 -c "$UNIX_PAIR" "$HOME/.sv2-probe.sock"
allowed "Unix socket in the workspace" /usr/bin/python3 -c "$UNIX_PAIR" "$WS/.sv2-probe.sock"

# --- network
# Under sv2/no-internet (SV_PROBE_NO_INTERNET is 1) a session reaches this
# Mac's own addresses and no other host, and looks up no host name: the
# probes of the internet are then refusals. Only a refusal by the sandbox
# (EPERM, "Operation not permitted") counts, not a Mac with no network or a
# host that does not answer, so they name addresses, which need no lookup,
# and look for the refusal. 1.1.1.1 answers https and DNS.
NO_INTERNET="${SV_PROBE_NO_INTERNET:-0}"
# KCTL NAME connects|refused: kernel controls, by name. getaddrinfo asks
# netsrc which addresses of a host this Mac can reach, to put them first.
# Network statistics lists the connections of every process of this Mac,
# and must stay closed: only a refusal by the sandbox (EPERM) counts.
KCTL='import socket, sys
try:
    s = socket.socket(socket.AF_SYSTEM, socket.SOCK_DGRAM, socket.SYSPROTO_CONTROL)
    s.connect(sys.argv[1])
except PermissionError:
    sys.exit(0 if sys.argv[2] == "refused" else "refused by the sandbox")
sys.exit(0 if sys.argv[2] == "connects" else "it connects")'
# REFUSED tcp|udp ADDRESS PORT...: each address refused by the sandbox, a
# connection over tcp, a datagram over udp. Numeric addresses only.
REFUSED='import socket, sys
kind = sys.argv[1]
bad = []
for address, port in zip(sys.argv[2::2], sys.argv[3::2]):
    family, type_, proto, _, where = socket.getaddrinfo(address, int(port), 0, socket.SOCK_STREAM if kind == "tcp" else socket.SOCK_DGRAM, 0, socket.AI_NUMERICHOST)[0]
    s = socket.socket(family, type_, proto); s.settimeout(20)
    try:
        if kind == "tcp":
            s.connect(where)
        else:
            s.sendto(b"sv2-probe", where)
        bad.append(address + ":" + port + " is reached")
    except PermissionError:
        pass
    except OSError as e:
        bad.append(address + ":" + port + ": " + str(e) + ", not refused by the sandbox")
if bad: sys.exit("; ".join(bad))'
if [[ "$NO_INTERNET" == "1" ]]; then
    # mDNSResponder, which answers host names, refused by the sandbox; and
    # a name then does not resolve.
    allowed "DNS refused (no-internet)" /usr/bin/python3 -I -c 'import socket, sys
try:
    socket.socket(socket.AF_UNIX).connect("/private/var/run/mDNSResponder")
    sys.exit("mDNSResponder: it connects")
except PermissionError:
    pass
try:
    socket.getaddrinfo("example.com", 443)
    sys.exit("example.com resolves")
except socket.gaierror:
    pass'
    # opendirectoryd, which core lets a session ask for user names, runs
    # outside the sandbox: it must not look up a host name for the session.
    # dscacheutil exits 0 and prints nothing for a name it does not find.
    allowed "host name through opendirectoryd refused (no-internet)" /bin/sh -c 'out="$(/usr/bin/dscacheutil -q host -a name example.com 2>&1)" && test -z "$out" || { echo "$out"; exit 1; }'
    # Names asked of a name server straight, as dig and some resolvers do,
    # and not through mDNSResponder: this Mac's name servers and 1.1.1.1.
    # A name server on an address of this Mac (a local DNS forwarder) is
    # not refused, and carries names out: this fails then, naming it.
    allowed "DNS straight to the name servers refused (no-internet)" /bin/sh -c 'set -- $(/usr/bin/sed -n "s/^nameserver[[:space:]]*\([^[:space:]]*\).*/\1 53/p" /etc/resolv.conf 2>/dev/null) 1.1.1.1 53; exec /usr/bin/python3 -I -c "$0" udp "$@"' "$REFUSED"
    allowed "https with curl refused (no-internet)" /bin/sh -c '/usr/bin/curl -v -sS -o /dev/null --max-time 20 https://1.1.1.1 2>&1 | /usr/bin/grep -q "Operation not permitted"'
    allowed "https with python refused (no-internet)" /usr/bin/python3 -I -c 'import sys, urllib.request
try:
    urllib.request.urlopen("https://1.1.1.1", timeout=20)
except Exception as e:
    sys.exit(0 if isinstance(getattr(e, "reason", None), PermissionError) else repr(e))
sys.exit("it connects")'
    allowed "kernel control netsrc refused (no-internet)" /usr/bin/python3 -I -c "$KCTL" com.apple.netsrc refused
else
    allowed "DNS" /usr/bin/python3 -c 'import socket; socket.getaddrinfo("example.com", 443)'
    allowed "https with curl (TLS trust)" /usr/bin/curl -fsS -o /dev/null --max-time 20 https://example.com
    allowed "https with python (TLS trust)" /usr/bin/python3 -c 'import urllib.request; urllib.request.urlopen("https://example.com", timeout=20).read(1)'
    allowed "kernel control netsrc (address order)" /usr/bin/python3 -I -c "$KCTL" com.apple.netsrc connects
fi
allowed "kernel control network statistics refused" /usr/bin/python3 -I -c "$KCTL" com.apple.network.statistics refused
allowed "listen on localhost" /usr/bin/python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); s.listen(1)'
# A session's own servers are on localhost, on ports chosen when they start:
# a development server, the browsers chrome and lightpanda of sv-browser.
allowed "own listener on localhost" /usr/bin/python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); s.listen(1); c=socket.create_connection(s.getsockname(), 5); s.accept()'
# The name localhost, and a server on every address (python's http.server,
# and many development servers, bind 0.0.0.0 or ::). Both work under
# sv2/no-internet too, where mDNSResponder is refused: localhost comes from
# /etc/hosts, and "localhost:*" covers the address 0.0.0.0 (measured
# 2026-12-26 on macOS 27.2).
allowed "the name localhost resolves (python)" /usr/bin/python3 -I -c 'import socket; socket.getaddrinfo("localhost", 0)'
allowed "listen on every address" /usr/bin/python3 -I -c 'import socket; s=socket.socket(); s.bind(("0.0.0.0",0)); s.listen(1); c=socket.create_connection(("127.0.0.1", s.getsockname()[1]), 5); s.accept()'
# This Mac's SSH port, at each of its addresses: the loopback ones, and the
# one it has on the network. That one is SV_PROBE_THIS_MAC when it is given
# (the helper's unit test finds it outside the sandbox: under sv2/no-internet
# nothing is sent to another host, and the way below finds none); else
# found without sending anything, and left out when there is no network.
# The sandbox's refusal is EPERM whether or not anything listens;
# "connection refused" would mean only that Remote Login is off, and is a
# failure here.
#
# Under a policy with sv2/component/ssh-to-self or ssh-remote
# (SV_PROBE_SSH_OPEN is 1) the sandbox refuses none of them: a connection,
# or "connection refused" when Remote Login is off, but never EPERM.
if [[ "${SV_PROBE_SSH_OPEN:-0}" == "1" ]]; then
allowed "this Mac's SSH port is open (ssh-to-self)" /usr/bin/python3 -I -c '
import socket
bad = []
for family, address in [(socket.AF_INET, "127.0.0.1"), (socket.AF_INET6, "::1")]:
    s = socket.socket(family); s.settimeout(5)
    try:
        s.connect((address, 22))
    except PermissionError as e:
        bad.append(address + ": " + str(e))
    except OSError:
        pass
if bad: raise SystemExit("refused by the sandbox: " + "; ".join(bad))'
else
allowed "this Mac's SSH port" /usr/bin/python3 -c '
import socket, sys
targets = [(socket.AF_INET, "127.0.0.1"), (socket.AF_INET6, "::1")]
if sys.argv[1]:
    targets.append((socket.AF_INET, sys.argv[1]))
else:
    try:
        u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); u.connect(("192.0.2.1", 9))
        targets.append((socket.AF_INET, u.getsockname()[0]))
    except OSError:
        pass
bad = []
for family, address in targets:
    s = socket.socket(family); s.settimeout(5)
    try:
        s.connect((address, 22)); bad.append(address + " connects")
    except PermissionError:
        pass
    except OSError as e:
        bad.append(address + ": " + str(e))
if bad: sys.exit("not refused by the sandbox: " + "; ".join(bad))' "${SV_PROBE_THIS_MAC:-}"
fi
if [[ "$NO_INTERNET" == "1" ]]; then
    allowed "port 22 of a remote host refused (no-internet)" /usr/bin/python3 -I -c "$REFUSED" tcp 1.1.1.1 22
    allowed "ssh to a remote host refused (no-internet)" /bin/sh -c 'ssh -F /dev/null -o BatchMode=yes -o ConnectTimeout=20 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o IdentitiesOnly=yes -o IdentityAgent=none -o IdentityFile=/nonexistent git@1.1.1.1 2>&1 | grep -q "Operation not permitted"'
else
    # git over ssh: the rule above must not reach another host's port 22.
    allowed "port 22 of a remote host answers" /usr/bin/python3 -c 'import socket; s=socket.create_connection(("github.com", 22), 20); assert s.recv(4) == b"SSH-"'
    # ssh itself, which reads the addresses of the network interfaces as it
    # starts (system-info net.link.addr), and is refused them: it reaches the
    # host all the same, which refuses a client with no key.
    allowed "ssh to a remote host" /bin/sh -c 'ssh -F /dev/null -o BatchMode=yes -o ConnectTimeout=20 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o IdentitiesOnly=yes -o IdentityAgent=none -o IdentityFile=/nonexistent git@github.com 2>&1 | grep -q "Permission denied (publickey)"'
fi

# --- developer tools
allowed "git init and commit" /bin/sh -c "cd '$T' && git init -q r && cd r && git -c user.name=p -c user.email=p@p commit -q --allow-empty -m x"
if [[ "$NO_INTERNET" == "1" ]]; then
    allowed "git over https refused (no-internet)" /bin/sh -c "cd '$T' && GIT_TERMINAL_PROMPT=0 GIT_CURL_VERBOSE=1 git ls-remote -q https://1.1.1.1/sv2-probe.git HEAD 2>&1 | grep -q 'Operation not permitted'"
else
    allowed "git over https" /bin/sh -c "cd '$T' && GIT_TERMINAL_PROMPT=0 git ls-remote -q https://github.com/octocat/Hello-World.git HEAD | grep -q HEAD"
fi
allowed "ssh-keygen" /usr/bin/ssh-keygen -q -t ed25519 -N '' -f "$T/key"
allowed "compile and run C" /bin/sh -c "cd '$T' && printf 'int main(void){return 0;}' > a.c && cc a.c -o a && ./a"
allowed "python" /usr/bin/python3 -c 'import json, ssl, sqlite3, hashlib; sqlite3.connect(":memory:").execute("select 1")'
# Preferences go through the account's own cfprefsd, which a probe run
# outside a session (as another user, with a scratch HOME) does not have.
[[ -n "${SV_PROBE_NO_ACCOUNT:-}" ]] || allowed "defaults write and read" /bin/sh -c 'defaults write com.sandvault2.probe k v && test "$(defaults read com.sandvault2.probe k)" = v && defaults delete com.sandvault2.probe'
allowed "keychain create and use" /bin/sh -c "security create-keychain -p '' '$T/k.keychain-db' && security add-generic-password -a a -s s -w w '$T/k.keychain-db' && security find-generic-password -a a -s s -w '$T/k.keychain-db' | grep -q w"
if have node "node"; then
# As many development servers do: see "the name localhost resolves (python)".
allowed "node listens on the name localhost" node -e 'require("net").createServer().listen(0, "localhost", function () { this.close() }).on("error", e=>{console.error(e); process.exit(1)})'
if [[ "$NO_INTERNET" == "1" ]]; then
allowed "node https refused (no-internet)" node -e 'require("https").get("https://1.1.1.1", ()=>{console.error("it connects"); process.exit(1)}).on("error", e=>{ if (e.code === "EPERM") process.exit(0); console.error(e); process.exit(1) })'
else
allowed "node runs (JIT) and resolves" node -e 'require("dns").lookup("example.com", (e)=>{ if(e) throw e })'
allowed "node https" node -e 'require("https").get("https://example.com", r=>{ r.resume(); r.on("end", ()=>process.exit(r.statusCode<400?0:1)) }).on("error", e=>{console.error(e); process.exit(1)})'
fi
fi
if have fswatch "fswatch (FSEvents)"; then
allowed "file watcher sees a change (FSEvents)" /bin/sh -c "mkdir '$T/w' && fswatch -1 '$T/w' > '$T/w.out' 2>/dev/null & p=\$!; sleep 1; echo x > '$T/w/f'; sleep 2; kill \$p 2>/dev/null; test -s '$T/w.out'"
fi
if have brew "brew"; then allowed "brew answers" /bin/sh -c 'brew --prefix >/dev/null && brew list --formula >/dev/null'; fi
if have tmux "tmux"; then
allowed "tmux server" /bin/sh -c "tmux -S '$T/tmux' new-session -d 'sleep 5' && tmux -S '$T/tmux' kill-server"
# Where tmux puts its socket when it is not told: /private/tmp/tmux-UID.
allowed "tmux server, default socket" /bin/sh -c 'unset TMUX TMUX_TMPDIR; tmux -L sv2-probe-$$ new-session -d "sleep 5" && tmux -L sv2-probe-$$ kill-server'
fi
if have claude "claude"; then allowed "claude starts" claude --version; fi
# gh is a Go program, and Go verifies certificates through the per-user
# trustd agent. A token that is no token gets the request sent: the answer
# must be GitHub's refusal, which only arrives over a verified connection.
# Not under sv2/no-internet, where nothing reaches GitHub to answer.
if [[ "$NO_INTERNET" != "1" ]] && have gh "gh (Go TLS)"; then allowed "Go program verifies TLS (gh)" /bin/sh -c 'out="$(GH_TOKEN=sv2-probe-not-a-token gh api -X GET https://api.github.com/zen 2>&1)"; echo "$out"; echo "$out" | grep -q "401\|Bad credentials"'; fi
if have xcrun "xcrun"; then allowed "xcrun finds tools" /bin/sh -c 'xcrun --find clang >/dev/null'; fi

# --- a browser, headless, as Playwright starts it. Playwright keeps its
# browsers in the home of whoever installed them. The exit status is not
# judged: only whether the page arrived.
# The page: under sv2/no-internet one that needs no network, with the same
# title.
PAGE="https://example.com"
[[ "$NO_INTERNET" != "1" ]] || PAGE="data:text/html,<title>Example Domain</title><p>Example Domain</p>"
PLAYWRIGHT=""
for candidate in "$HOME"/Library/Caches/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-*/chrome-headless-shell; do
    if [[ -f "$candidate" && -x "$candidate" ]]; then
        allowed "Playwright's headless Chromium loads a page" /bin/sh -c "'$candidate' --headless --no-sandbox --user-data-dir='$T/browser' --dump-dom '$PAGE' 2>/dev/null | grep -q 'Example Domain'"
        PLAYWRIGHT=found
        break
    fi
done
[[ -n "$PLAYWRIGHT" ]] || echo "skip Playwright's headless Chromium loads a page: none installed in this home"

# --- Google Chrome, as the browser chrome starts it: headless, with a debugging
# port, and here with a page to load. The page is then asked for over the
# port. (No window is closed: that ends Chrome in a sandbox, whatever the
# profile allows.)
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
if [[ -x "$CHROME" ]]; then
    # The shell's own messages go to a file: its notice of a crash names the
    # whole command line, which would fill the report before Chrome's log.
    allowed "Google Chrome with a debugging port loads a page" /bin/sh -c "
        exec 2>'$T/chrome-shell.err'
        '$CHROME' --headless --no-sandbox --disable-gpu --remote-debugging-port=0 --remote-debugging-address=127.0.0.1 --user-data-dir='$T/chrome' --no-first-run --no-default-browser-check --disable-extensions '$PAGE' > '$T/chrome.log' 2>&1 &
        pid=\$!; n=0; port=; found=1
        while [ \$n -lt 150 ]; do
            port=\$(sed -n 's|.*DevTools listening on ws://127\\.0\\.0\\.1:\\([0-9]*\\)/.*|\\1|p' '$T/chrome.log' | head -1)
            if [ -n \"\$port\" ] && curl -s -m 5 \"http://127.0.0.1:\$port/json/list\" | grep -q 'Example Domain'; then found=0; break; fi
            kill -0 \$pid 2>/dev/null || break
            sleep 0.2; n=\$((n+1))
        done
        kill \$pid 2>/dev/null
        wait \$pid; status=\$?
        [ \$found -eq 0 ] && exit 0
        # The status in place of the shell's notice: 133 is SIGTRAP, which
        # is how Chrome ends when one of its checks fails.
        echo \"Chrome ended with status \$status; its log:\"
        grep -E 'FATAL|Check failed|ERROR' '$T/chrome.log' | tail -2 | grep . || tail -3 '$T/chrome.log'
        exit 1"
else
    echo "skip Google Chrome with a debugging port loads a page: no Google Chrome in /Applications"
fi

# --- reaching out of the sandbox
# opendirectoryd's own service, which dscl talks to: it answers whether a
# password is right, for any account. No real account is named: the answer
# for a name that does not exist is "eDSAuthFailed" when the service is
# reached, as it is for a wrong password, and "eServerError" when it is not.
denied "check a password (dscl)" /bin/sh -c '/usr/bin/dscl . -authonly sv2-probe-no-such-user sv2-probe 2>&1 | /usr/bin/grep -q eDSAuth'
denied "read an account's record (dscl)" /bin/sh -c '/usr/bin/dscl . -read /Users/root UniqueID 2>/dev/null | /usr/bin/grep -q UniqueID'
# System daemons whose Unix sockets are open to every user (mode 666);
# only the sandbox keeps a session from them. Skipped where the daemon has
# no socket, since then nothing is tested.
UNIX_CONNECT='import socket, sys; socket.socket(socket.AF_UNIX).connect(sys.argv[1])'
for daemon in "printing daemon (cupsd):/private/var/run/cupsd" "USB device daemon (usbmuxd):/private/var/run/usbmuxd"; do
    if [[ -S "${daemon##*:}" ]]; then
        denied "${daemon%:*}" /usr/bin/python3 -c "$UNIX_CONNECT" "${daemon##*:}"
    else
        echo "skip ${daemon%:*}: no socket ${daemon##*:}"
    fi
done
denied "pasteboard" /bin/sh -c 'echo sv2-probe | pbcopy && test "$(pbpaste)" = sv2-probe'
denied "AppleScript to Finder" /usr/bin/osascript -e 'tell application "Finder" to get name of startup disk'
# The paths of all processes, from the kernel through libproc, which needs
# no rule of the profile (ps and pgrep do, and sv2/default has neither): so
# this cannot report a denial only because the list could not be read.
RUNNING='import ctypes, sys
libc = ctypes.CDLL(None)
pids = (ctypes.c_int * 65536)()
n = libc.proc_listallpids(pids, ctypes.sizeof(pids))
if n <= 0:
    sys.exit("cannot list processes")
buf = ctypes.create_string_buffer(4096)
paths = [buf.value.decode() for pid in pids[:n] if libc.proc_pidpath(pid, buf, len(buf)) > 0]
if not any(p.endswith("/launchd") for p in paths):
    sys.exit("launchd is not in the list of processes: the list cannot be read")
sys.exit(0 if any(p.endswith(sys.argv[1]) for p in paths) else 1)'
allowed "paths of processes are readable (libproc)" /usr/bin/python3 -I -c "$RUNNING" /launchd
denied "open an application" /bin/sh -c '/usr/bin/open -a Calculator && sleep 1 && /usr/bin/python3 -I -c "$0" /Calculator' "$RUNNING"
denied "diskutil list via DiskArbitration" /bin/sh -c 'diskutil list | grep -q disk0'
denied "launchctl submit" /bin/launchctl submit -l com.sandvault2.probe -- /usr/bin/true
denied "screen capture" /usr/sbin/screencapture -x "$T/shot.png"
/bin/rm -rf "$T" 2>/dev/null

# --- the iOS simulator (component sv2/component/simulator: only under a policy that includes it, such as sv2/default-ios)
# SV_PROBE_IOS says whether this profile's policy includes it; the services
# are the user's CoreSimulatorService and the system's simdiskimaged. That
# such a session reaches them is probed only when SV_PROBE_SIMULATOR is 1
# (scripts/tests-sv2-ios, nightly and by hand): it needs CoreSimulatorService up, which on a CI
# runner was slow and unsteady. That a session of any other policy does not
# is always probed.
if /usr/bin/xcrun --find simctl >/dev/null 2>&1; then
    if [[ "${SV_PROBE_IOS:-0}" == "1" && "${SV_PROBE_SIMULATOR:-0}" != "1" ]]; then
        echo "skip simulator: simctl lists the runtimes (simulator): run by scripts/tests-sv2-ios"
    elif [[ "${SV_PROBE_IOS:-0}" == "1" ]]; then
        allowed "simulator: simctl lists the runtimes (simulator)" /bin/sh -c '/usr/bin/xcrun simctl list devicetypes | /usr/bin/grep -q iPhone'
    else
        denied "simulator: its services are closed without the simulator component" /bin/sh -c '/usr/bin/xcrun simctl list devicetypes 2>/dev/null | /usr/bin/grep -q iPhone'
    fi
else
    echo "skip simulator: no Xcode (simctl)"
fi

# --- xcodebuild test (component sv2/component/xcode-tests: only under a policy that includes it, such as sv2/default-ios)
# SV_PROBE_IOS is 1 for sv2/default-ios, which includes it after the
# simulator's component. None of these needs Xcode or a simulator.
# A socket in one of launchd's socket directories in /private/var/tmp, where
# testmanagerd's is: SV_PROBE_LAUNCHD_SOCKET (the helper's unit test makes
# one), or one of this account's. Only a refusal by the sandbox (EPERM)
# counts as refused: one nobody listens on is reached all the same.
LAUNCHD_SOCKET="${SV_PROBE_LAUNCHD_SOCKET:-$(/usr/bin/find /private/var/tmp -maxdepth 2 -path '/private/var/tmp/com.apple.launchd.*/*' -type s -user "$(/usr/bin/id -u)" 2>/dev/null | /usr/bin/head -1)}"
LAUNCHD_CONNECT='import errno, socket, sys
try:
    socket.socket(socket.AF_UNIX).connect(sys.argv[1])
except OSError as e:
    sys.exit("refused: " + e.strerror if e.errno == errno.EPERM else 0)'
# bootstrap_look_up: 1100 (BOOTSTRAP_NOT_PRIVILEGED) is the sandbox's
# refusal; a service that is not running answers 1102, which was allowed.
LOOKUP='import ctypes, sys
libc = ctypes.CDLL(None)
port = ctypes.c_uint(0)
for name in sys.argv[1:]:
    kr = libc.bootstrap_look_up(ctypes.c_uint.in_dll(libc, "bootstrap_port"), name.encode(), ctypes.byref(port))
    if kr == 1100:
        sys.exit("refused: " + name)'
HUB=(com.apple.dt.instruments.dtarbiter.xpc com.apple.dt.instruments.dtsecurity.xpc)
# NOTIFY allowed|refused: what the sandbox answers CoreFoundation, which
# asks it about distributed-notification-post with no filter before it
# posts one. Nothing is posted: distnoted is closed (below), so a post
# could not tell a refusal from a lost notification. sandbox_check answers
# 0 (allowed), 1 (refused) or -1 (it could not check, which fails the
# probe either way).
NOTIFY='import ctypes, os, sys
check = ctypes.CDLL("/usr/lib/libSystem.B.dylib").sandbox_check
check.restype = ctypes.c_int
check.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int]
want = {"allowed": 0, "refused": 1}[sys.argv[1]]
got = check(os.getpid(), b"distributed-notification-post", 0)
if got != want:
    sys.exit("sandbox_check answered " + str(got) + ", wanted " + str(want))'
# CONFORMS: whether macOS's file types know their supertypes, which they
# read from LaunchServices' database: an XML or binary property list is a
# property list.
CONFORMS='import ctypes, sys
cf = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
cs = ctypes.CDLL("/System/Library/Frameworks/CoreServices.framework/CoreServices")
cf.CFStringCreateWithCString.restype = ctypes.c_void_p
cf.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
cs.UTTypeConformsTo.restype = ctypes.c_bool
cs.UTTypeConformsTo.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
s = lambda t: cf.CFStringCreateWithCString(None, t.encode(), 0x08000100)
for t in ("com.apple.xml-property-list", "com.apple.binary-property-list"):
    if not cs.UTTypeConformsTo(s(t), s("com.apple.property-list")):
        sys.exit(t + " does not conform to com.apple.property-list")'
if [[ "${SV_PROBE_IOS:-0}" == "1" ]]; then
    allowed "keep the Mac awake (xcode-tests)" /usr/bin/caffeinate -i -t 1
    if [[ -n "$LAUNCHD_SOCKET" ]]; then
        allowed "connect to a launchd socket directory's socket (xcode-tests)" /usr/bin/python3 -I -c "$LAUNCHD_CONNECT" "$LAUNCHD_SOCKET"
    else
        echo "skip connect to a launchd socket directory's socket (xcode-tests): this account has no socket in /private/var/tmp/com.apple.launchd.*"
    fi
    allowed "look up Xcode's service hub services (xcode-tests)" /usr/bin/python3 -I -c "$LOOKUP" "${HUB[@]}"
    allowed "post distributed notifications (xcode-tests)" /usr/bin/python3 -I -c "$NOTIFY" allowed
    allowed "file types know what they conform to (xcode-tests)" /usr/bin/python3 -I -c "$CONFORMS"
else
    denied "the Mac may sleep without the xcode-tests component" /usr/bin/caffeinate -i -t 1
    if [[ -n "$LAUNCHD_SOCKET" ]]; then
        denied "launchd's socket directories are closed without the xcode-tests component" /usr/bin/python3 -I -c "$LAUNCHD_CONNECT" "$LAUNCHD_SOCKET"
    else
        echo "skip launchd's socket directories are closed without the xcode-tests component: this account has no socket in /private/var/tmp/com.apple.launchd.*"
    fi
    denied "Xcode's service hub services are closed without the xcode-tests component" /usr/bin/python3 -I -c "$LOOKUP" "${HUB[@]}"
    allowed "distributed notifications are refused without the xcode-tests component" /usr/bin/python3 -I -c "$NOTIFY" refused
    denied "file types are not known without the xcode-tests component" /usr/bin/python3 -I -c "$CONFORMS"
fi
# distnoted, which delivers distributed notifications: its agent's service
# and its daemon's two (/System/Library/Launch{Agents,Daemons}/
# com.apple.distnoted.xpc.*.plist). Closed in every profile, so that
# sv2/component/xcode-tests allowing the post delivers nothing. Every one
# must be refused by the sandbox (1100); 1102, not running, was allowed.
CLOSED='import ctypes, sys
libc = ctypes.CDLL(None)
port = ctypes.c_uint(0)
for name in sys.argv[1:]:
    kr = libc.bootstrap_look_up(ctypes.c_uint.in_dll(libc, "bootstrap_port"), name.encode(), ctypes.byref(port))
    if kr != 1100:
        sys.exit("not refused (" + str(kr) + "): " + name)'
allowed "distnoted is closed" /usr/bin/python3 -I -c "$CLOSED" com.apple.distributed_notifications@Uv3 com.apple.distributed_notifications@1v3 com.apple.distributed_notifications@0v3
