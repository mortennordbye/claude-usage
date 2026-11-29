# AGENTS.md

Guidance for coding agents (Claude Code and others) working in this repository.

## Commands

| Task | Command |
| ---- | ------- |
| Build | `cargo build` |
| Test | `cargo test` |
| Lint | `cargo clippy --all-targets -- -D warnings` |
| Format | `cargo fmt --all` (check with `--check`) |
| Render a frame | `cargo run --release -- --snapshot out.html --view 1 --size 140x48` |
| Render demo data | add `--demo` (use this for any image that leaves the machine) |

The verification gate before calling anything done:

```bash
cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test
```

## Layout

- `src/data.rs`: reads `~/.claude/projects/**/*.jsonl`, the cache, project names
- `src/stats.rs`: everything a view shows, computed once per data or range change
- `src/pricing.rs`: Claude API list prices and the cost of one reply
- `src/limits.rs`: plan limits from `~/.claude/state/usage-limits.json`
- `src/ui.rs`: layout and widgets; `src/theme.rs`: colours
- `src/snapshot.rs`: `--snapshot` HTML render and the `--demo` data

## Things that will bite you

- **Logs are append-only and still being written.** Read from the stored offset and stop
  at a line without a trailing newline; it is not finished yet.
- **One reply is several lines.** Streaming writes one line per content block, all with
  the same message id and usage. Count each message id once.
- **Claude Code deletes logs after 30 days.** Cache entries for deleted files are the only
  copy left. Never drop them, also not on a rescan.
- **The cache format has a version.** A change to `FileEntry` or `RawRec` bumps
  `CACHE_VERSION` and adds a migration from the old format, as `migrate_v1` does.
- **Prices change.** Update `src/pricing.rs` and `PRICES_DATE` from the pricing page; never
  guess a price for a new model, leave it unpriced.
- **Real data is private.** Screenshots for the README or issues come from `--demo`.
- **Colours are brand tokens.** Use `theme.rs`; green (`lit`) is used once per view.

## Conventions

- Commits follow Conventional Commits: release-please computes versions from them, and
  this repo has no PR-title check to catch mistakes.
- Never commit secrets or credentials.
