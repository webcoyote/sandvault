// Spikes TASK-0119 and TASK-0122: does sandbox_check(3, private) give the same answer as
// the real operation, for the process it runs in, under sandbox-exec?
//
// Written for the spike from the technique in Paul Smith's probe.c
// (git show ef3ffc6:migration-notes/probe.c); not his code. sandbox_check
// is not a documented API: the prototype and the filter type numbers are
// from Apple's open-source WebKit (SandboxSPI.h); the flag values are read
// from the constants libsystem_sandbox exports.
//
// usage: probe [-p PID] [-c] QUESTION...
//   QUESTION is KIND:ARG, one of
//     mach:NAME      mach-lookup (global-name NAME)       vs bootstrap_look_up
//     read:PATH      file-read-data (path PATH)           vs open(O_RDONLY)
//     write:PATH     file-write-data (path PATH)          vs open(O_WRONLY), no write
//     create:PATH    file-write-create (path PATH)        vs open(O_CREAT|O_EXCL)
//     pcreate:PATH   file-write-create (path dirname PATH) vs open(O_CREAT|O_EXCL) of PATH
//     meta:PATH      file-read-metadata (path PATH)       vs stat(2)
//     lmeta:PATH     file-read-metadata (path PATH)       vs lstat(2)
//     connect:PATH   network-outbound (path PATH)         vs connect(2) to a unix socket
//   -p PID   check PID instead of this process, and do not try the operation
//   -c       add SANDBOX_CHECK_CANONICAL to the check
//   -n       add SANDBOX_CHECK_NOFOLLOW to the check
// Prints one line per question: KIND ARG check=N real=WORD VERDICT, where
// VERDICT is agree, DISAGREE, n/a (the real operation failed for a reason
// that is not the sandbox, e.g. ENOENT), or - (with -p).
#include <errno.h>
#include <fcntl.h>
#include <libgen.h>
#include <mach/mach.h>
#include <servers/bootstrap.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

extern int sandbox_check(pid_t pid, const char *operation, int type, ...);
extern const int SANDBOX_CHECK_NO_REPORT;
extern const int SANDBOX_CHECK_CANONICAL;
extern const int SANDBOX_CHECK_NOFOLLOW;

enum { FILTER_PATH = 1, FILTER_GLOBAL_NAME = 2 };

static pid_t target;
static int extra_flags;

// 0 allowed, 1 refused, -1 error (errno set).
static int check(const char *op, int filter, const char *arg) {
    return sandbox_check(target, op, filter | SANDBOX_CHECK_NO_REPORT | extra_flags, arg);
}

// "ok", or what refused it. For mach, the bootstrap error names.
static const char *real_mach(const char *name) {
    mach_port_t port = MACH_PORT_NULL;
    kern_return_t kr = bootstrap_look_up(bootstrap_port, name, &port);
    if (port != MACH_PORT_NULL)
        mach_port_deallocate(mach_task_self(), port);
    switch (kr) {
    case KERN_SUCCESS: return "ok";
    case BOOTSTRAP_NOT_PRIVILEGED: return "refused(1100)";
    case BOOTSTRAP_UNKNOWN_SERVICE: return "unknown(1102)";
    default: {
        static char buf[32];
        snprintf(buf, sizeof buf, "kr=%d", kr);
        return buf;
    }
    }
}

static const char *errword(int ok) { return ok ? "ok" : strerror(errno); }

static const char *real_open(const char *path, int flags) {
    int fd = open(path, flags, 0600);
    int ok = fd >= 0;
    const char *w = errword(ok);
    if (ok)
        close(fd);
    return w;
}

static const char *real_stat(const char *path, int follow) {
    struct stat st;
    return errword((follow ? stat(path, &st) : lstat(path, &st)) == 0);
}

static const char *real_connect(const char *path) {
    struct sockaddr_un a;
    memset(&a, 0, sizeof a);
    a.sun_family = AF_UNIX;
    strncpy(a.sun_path, path, sizeof a.sun_path - 1);
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s < 0)
        return errword(0);
    int ok = connect(s, (struct sockaddr *)&a, sizeof a) == 0;
    const char *w = errword(ok);
    close(s);
    return w;
}

// What the real operation's result says of the sandbox: 0 allowed (it
// succeeded, or the lookup found no such name: 1102 comes after the
// sandbox let the lookup through), 1 refused (EPERM, the sandbox's errno
// for files and sockets, or 1100), -1 it failed before the sandbox said
// anything that shows (ENOENT, EACCES, ...).
static int real_verdict(const char *w) {
    if (!strcmp(w, "ok") || !strcmp(w, "unknown(1102)"))
        return 0;
    if (!strcmp(w, strerror(EPERM)) || !strcmp(w, "refused(1100)"))
        return 1;
    return -1;
}

int main(int argc, char **argv) {
    int i = 1;
    for (; i < argc && argv[i][0] == '-'; i++) {
        if (!strcmp(argv[i], "-p") && i + 1 < argc)
            target = (pid_t)atoi(argv[++i]);
        else if (!strcmp(argv[i], "-c"))
            extra_flags |= SANDBOX_CHECK_CANONICAL;
        else if (!strcmp(argv[i], "-n"))
            extra_flags |= SANDBOX_CHECK_NOFOLLOW;
        else
            return fprintf(stderr, "probe: unknown option %s\n", argv[i]), 2;
    }
    if (!target)
        target = getpid();
    int other = target != getpid();
    for (; i < argc; i++) {
        char *q = argv[i], *arg = strchr(q, ':');
        if (!arg)
            return fprintf(stderr, "probe: %s is not KIND:ARG\n", q), 2;
        *arg++ = 0;
        int c;
        const char *w = "-";
        if (!strcmp(q, "mach")) {
            c = check("mach-lookup", FILTER_GLOBAL_NAME, arg);
            if (!other) w = real_mach(arg);
        } else if (!strcmp(q, "read")) {
            c = check("file-read-data", FILTER_PATH, arg);
            if (!other) w = real_open(arg, O_RDONLY);
        } else if (!strcmp(q, "write")) {
            c = check("file-write-data", FILTER_PATH, arg);
            if (!other) w = real_open(arg, O_WRONLY);
        } else if (!strcmp(q, "create")) {
            c = check("file-write-create", FILTER_PATH, arg);
            if (!other) w = real_open(arg, O_WRONLY | O_CREAT | O_EXCL);
        } else if (!strcmp(q, "pcreate")) {
            char parent[1024];
            strncpy(parent, arg, sizeof parent - 1);
            parent[sizeof parent - 1] = 0;
            c = check("file-write-create", FILTER_PATH, dirname(parent));
            if (!other) w = real_open(arg, O_WRONLY | O_CREAT | O_EXCL);
        } else if (!strcmp(q, "meta") || !strcmp(q, "lmeta")) {
            c = check("file-read-metadata", FILTER_PATH, arg);
            if (!other) w = real_stat(arg, q[0] == 'm');
        } else if (!strcmp(q, "connect")) {
            c = check("network-outbound", FILTER_PATH, arg);
            if (!other) w = real_connect(arg);
        } else {
            return fprintf(stderr, "probe: unknown kind %s\n", q), 2;
        }
        int cerr = c < 0 ? errno : 0;
        int r = other ? -1 : real_verdict(w);
        const char *verdict = other ? "-"
            : c < 0 ? "ERROR"
            : r < 0 ? "n/a"
            : c == r ? "agree" : "DISAGREE";
        printf("%s\t%s\tcheck=%d%s%s\treal=%s\t%s\n", q, arg, c,
               c < 0 ? " " : "", c < 0 ? strerror(cerr) : "", w, verdict);
    }
    return 0;
}
