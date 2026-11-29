# Security Policy

## Supported Versions

Only the latest release is actively supported with security updates.

## Reporting a Vulnerability

Please do not report security vulnerabilities through public GitHub issues.
Use the "Report a vulnerability" button under this repository's **Security** tab
(private vulnerability reporting is enabled). You will receive an acknowledgement
within 48 hours.

## Scope notes

`claude-usage` makes no network calls and opens no listening socket. It reads files under
`~/.claude` and `~/.claude.json` and never changes them. From `~/.claude.json` it reads only
the signed-in account's id, email and display name; it never reads credentials. The only
file it writes is its own cache (`~/Library/Caches/claude-usage/cache.bin` on macOS,
`~/.cache/claude-usage/cache.bin` on Linux), which holds token counts, timestamps, model
names, working directories and session ids, and no message content.
