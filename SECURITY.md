# Security Policy

## Reporting a vulnerability

Please report security vulnerabilities privately using GitHub's
vulnerability reporting form:

https://github.com/webcoyote/sandvault/security/advisories/new

Do not open a public issue, pull request, or discussion for a suspected
vulnerability.

Sandbox escapes are the most important class to report: any way for code
running as the sandbox user to read, write, or execute as the host user or
root, or to reach host-user services or credentials.

A useful report includes:

- the sandvault version (`sv --version` or `sv2 --version`) and macOS version
- steps to reproduce, ideally a minimal proof of concept
- the impact: what the sandbox user can do that it should not

## Supported versions

Fixes are made against the latest release. Please confirm the issue
reproduces on it before reporting.

- **sv2** gets all fixes.
- **sv** gets security fixes.
