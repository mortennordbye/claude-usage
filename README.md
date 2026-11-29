<div align="center">

<img src="assets/icon.svg" alt="" width="112" height="112">

# claude-usage

### Your Claude Code usage in the terminal: plan limits, tokens per day, model and project, all time.

[![Rust](https://img.shields.io/badge/Rust-1f3322?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org) [![Ratatui](https://img.shields.io/badge/Ratatui-1f3322?style=flat-square)](https://ratatui.rs) [![Claude Code](https://img.shields.io/badge/Claude%20Code-1f3322?style=flat-square&logo=anthropic&logoColor=white)](https://claude.com/claude-code) [![macOS · Linux](https://img.shields.io/badge/macOS%20·%20Linux-1f3322?style=flat-square&logo=apple&logoColor=white)](#install)<br>
[![CI](https://img.shields.io/github/actions/workflow/status/mortennordbye/claude-usage/ci.yml?branch=main&style=flat-square&labelColor=1f3322&label=CI)](https://github.com/mortennordbye/claude-usage/actions/workflows/ci.yml) [![OpenSSF Scorecard](https://img.shields.io/ossf-scorecard/github.com/mortennordbye/claude-usage?style=flat-square&labelColor=1f3322&label=openssf%20scorecard)](https://scorecard.dev/viewer/?uri=github.com/mortennordbye/claude-usage) [![License](https://img.shields.io/github/license/mortennordbye/claude-usage?style=flat-square&labelColor=1f3322&color=65a16e)](LICENSE) [![Last commit](https://img.shields.io/github/last-commit/mortennordbye/claude-usage?style=flat-square&labelColor=1f3322&color=65a16e)](https://github.com/mortennordbye/claude-usage/commits/main) [![Stars](https://img.shields.io/github/stars/mortennordbye/claude-usage?style=flat-square&labelColor=1f3322&color=65a16e)](https://github.com/mortennordbye/claude-usage/stargazers)

Claude Code keeps a log of every reply on your disk, with the model and the token counts.
claude-usage reads those logs and shows them as one screen. It runs locally, reads only,
and sends nothing anywhere.

<img src="docs/overview.png" alt="The Overview tab, with made-up demo data" width="900">

</div>

---

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/mortennordbye/claude-usage/main/scripts/install.sh | sh
claude-usage
```

The script puts the binary in `~/.local/bin`. To build from source instead:
`cargo install --git https://github.com/mortennordbye/claude-usage`.

Use a terminal of 140 × 46 or larger. Truecolor terminals (Ghostty, iTerm2, WezTerm, kitty)
show the exact colours; others get the nearest of 256.

### Plan limits

The 5-hour and 7-day limits are not in the logs. Claude Code gives them only to your status
line script. Add this to the top of your status line script, after it reads its input into
`$input` (it needs `jq`):

```bash
# Save the plan limits per account for claude-usage. Runs in the background.
save_limits() {
  local f="$HOME/.claude/state/usage-limits.json" acct prev='{}'
  acct=$(jq -c '.oauthAccount // empty | {id: .accountUuid, name: (.displayName // ""), email: (.emailAddress // ""), org: (.organizationName // "")}' "$HOME/.claude.json" 2>/dev/null)
  [[ -z $acct ]] && return
  [[ -s $f ]] && prev=$(cat "$f")
  jq -c --argjson a "$acct" --argjson prev "$prev" --argjson now "$(date +%s)" '
    select(.rate_limits.five_hour or .rate_limits.seven_day)
    | . as $in
    | $prev | .current = $a.id
    | .accounts[$a.id] = ($a + {saved_at: $now, five_hour: $in.rate_limits.five_hour, seven_day: $in.rate_limits.seven_day})
  ' <<<"$input" >"$f.tmp.$$" 2>/dev/null && [[ -s "$f.tmp.$$" ]] && mv "$f.tmp.$$" "$f"
  rm -f "$f.tmp.$$"
}
save_limits &>/dev/null &
```

Without it, the Plan limits panel says "no data yet" and everything else still works. Limits
are kept per account, so switching accounts does not lose the other one.

---

## Overview

| Tab | Shows |
| --- | ----- |
| Overview | All-time totals and the split by token type, plan limits, pace in the 5-hour window, today, output per model, a 13-week activity map, recent replies, top projects |
| Days | One row per day in the range: output, input, cache read, cache write, messages, sessions |
| Projects | One row per project (the git repo of the working directory) |
| Sessions | One row per session, newest first, with its main model |
| Usage | Tokens per model with the cache-write split (5 minutes, 1 hour), the cost at Claude API list prices, cache hit rate and saving, cost per day and per project |

| Key | Action |
| --- | ------ |
| `tab`, `1`–`5` | change tab |
| `←` `→` | range: 7, 30 or 90 days |
| `↑` `↓`, `PgUp` `PgDn` | scroll a table |
| `r` | read all logs again |
| `q` | quit |

### API-equivalent cost

The Usage tab shows what the same tokens would cost on the Claude API at list prices. On a
Pro or Max plan you do not pay this; it shows the value of what you used. Each reply is
priced by token kind: input, output, cache read, 5-minute and 1-hour cache writes. Fast
mode (2 ×), US-only inference (1.1 ×) and Haiku 5.5's long-prompt tier (5 ×) are applied
when the log says so. A model with no price in `src/pricing.rs` is left out of the totals
and the tab says how many replies that is. Days covered only by `stats-cache.json` are
priced as 1-hour writes and marked "estimate".

<img src="docs/usage.png" alt="The Usage tab, with made-up demo data" width="900">

### Where the numbers come from

| Source | Used for |
| ------ | -------- |
| `~/.claude/projects/**/*.jsonl` | every reply: time, model, tokens, project, session. Lines with the same message id count once |
| `~/.claude/state/usage-limits.json` | plan limits, written by the status line snippet above |
| `~/.claude/stats-cache.json` | totals for days whose logs are gone, so All time reaches back to your first session |
| `~/.claude.json` | which account is signed in now |

Claude Code deletes logs older than `cleanupPeriodDays` (30 by default). claude-usage keeps
what it has read in its cache (`~/Library/Caches/claude-usage` on macOS,
`~/.cache/claude-usage` on Linux), so open it at least once a month to keep the full
history. If neither source covers some days, All time names the gap.

The pace estimate assumes the logs on this machine are all the use of the account.

---

## Repository structure

```text
claude-usage/
├── src/
│   ├── data.rs      # log reader, cache, project names
│   ├── stats.rs     # numbers per view
│   ├── limits.rs    # plan limits per account
│   ├── ui.rs        # layout and widgets
│   ├── theme.rs     # colours
│   └── snapshot.rs  # --snapshot: render one frame to HTML (and --demo data)
├── scripts/
│   └── install.sh   # the curl installer
└── .github/
    └── workflows/   # CI, security and release pipelines
```

---

## Workflows

| Workflow | Trigger | Purpose |
| -------- | ------- | ------- |
| CI | push, PR | format, clippy, tests and a demo render on Ubuntu and macOS, shellcheck |
| Dependency Review | PR | block known-vulnerable dependency changes |
| Scorecard | push, weekly | OpenSSF supply-chain grade |
| Release Please | push to `main` | release PR and changelog from Conventional Commits |
| Release Binaries | called by Release Please | macOS universal and Linux binaries on each release |
| Dependabot auto-merge | Dependabot PR | merge grouped updates once checks pass |

Versions come from the commit messages, so commits follow Conventional Commits
(`feat:`, `fix:`, `docs:`, `chore:`).

---

<div align="center">

### ⭐ Star this repo if you find it useful ⭐

<a href="https://www.star-history.com/#mortennordbye/claude-usage&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=mortennordbye/claude-usage&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=mortennordbye/claude-usage&type=Date" />
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=mortennordbye/claude-usage&type=Date" width="600" />
  </picture>
</a>

Made by [Morten Victor Nordbye](https://nordbye.it)

</div>
