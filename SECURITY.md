# Security policy / Политика безопасности

## Supported versions

Only the latest release is supported. Security fixes are published as new releases.

## Reporting a vulnerability

Please **do not** open a public issue for security problems. Report privately:

- Use GitHub Security Advisories on the repository ("Report a vulnerability"), or
- Contact the maintainer through the repository's private contact channel.

Include: affected version, Windows build, reproduction steps, and impact. You should
receive an acknowledgement within a few days. Please allow time for a fix before
public disclosure.

## Scope

- WinDivert driver handling and UAC elevation.
- DNS-over-HTTPS request/response parsing.
- TLS ClientHello parsing and fragmentation.
- Installer/uninstaller scripts.

Out of scope: vulnerabilities in third-party dependencies (report them upstream),
and behaviour of fourth-party DPI systems.

## Privacy

KVARCDPI has no telemetry, no analytics and no remote configuration. Debug logging is
off by default; when enabled it writes `dpi-bypass.log` next to the executable and
contains only diagnostic information (ports, sequence numbers, DNS domains queried).
Do not enable debug mode if you consider those details sensitive.
