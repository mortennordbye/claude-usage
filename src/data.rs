//! Reads Claude Code session logs (~/.claude/projects/**/*.jsonl), read only.
//! Logs are append-only, so each file is read from the last complete line on.

use anyhow::Result;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const CACHE_VERSION: u32 = 2;

#[derive(Serialize, Deserialize, Clone, Default)]
struct FileEntry {
    size: u64,
    offset: u64,
    cwd: String,
    session: String,
    models: Vec<String>,
    recs: Vec<RawRec>,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
struct RawRec {
    id: u64,
    ts: i64,
    model: u16,
    tok: [u64; 4],
    /// Part of the cache write (`tok[CW]`) with the 1-hour TTL; the rest is 5-minute.
    cw1h: u64,
    flags: u8,
}

/// Reply flags that change the price.
pub const FAST: u8 = 1;
pub const US_ONLY: u8 = 2;

/// Cache format version 1, read once to migrate: it holds the only copy of deleted logs.
mod v1 {
    use serde::Deserialize;
    use std::collections::HashMap;
    use std::path::PathBuf;

    #[derive(Deserialize)]
    pub struct Rec {
        pub id: u64,
        pub ts: i64,
        pub model: u16,
        pub tok: [u64; 4],
    }
    #[derive(Deserialize)]
    pub struct Entry {
        pub size: u64,
        pub offset: u64,
        pub cwd: String,
        pub session: String,
        pub models: Vec<String>,
        pub recs: Vec<Rec>,
    }
    #[derive(Deserialize)]
    pub struct Cache {
        pub version: u32,
        pub files: HashMap<PathBuf, Entry>,
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Cache {
    version: u32,
    files: HashMap<PathBuf, FileEntry>,
}

/// Token kinds, in this order everywhere.
pub const IN: usize = 0;
pub const OUT: usize = 1;
pub const CR: usize = 2;
pub const CW: usize = 3;

#[derive(Clone, Copy)]
pub struct Msg {
    pub ts: i64,
    pub model: u16,
    pub project: u16,
    pub session: u32,
    pub tok: [u64; 4],
    pub cw1h: u64,
    pub flags: u8,
}

/// Totals that Claude Code kept in ~/.claude/stats-cache.json, for days whose logs are gone.
#[derive(Default)]
pub struct History {
    pub until: Option<chrono::NaiveDate>,
    pub first: Option<chrono::NaiveDate>,
    pub tok: [u64; 4],
    /// Tokens per model id, for the cost estimate of days whose logs are gone.
    pub per_model: Vec<(String, [u64; 4])>,
    pub sessions: u64,
    pub days: Vec<chrono::NaiveDate>,
}

#[derive(Deserialize)]
struct StatsCache {
    #[serde(rename = "lastComputedDate")]
    last: Option<String>,
    #[serde(rename = "firstSessionDate")]
    first: Option<String>,
    #[serde(rename = "totalSessions", default)]
    sessions: u64,
    #[serde(rename = "modelUsage", default)]
    models: HashMap<String, ModelUsage>,
    #[serde(rename = "dailyActivity", default)]
    daily: Vec<DailyActivity>,
}

#[derive(Deserialize)]
struct ModelUsage {
    #[serde(rename = "inputTokens", default)]
    input: u64,
    #[serde(rename = "outputTokens", default)]
    output: u64,
    #[serde(rename = "cacheReadInputTokens", default)]
    cache_read: u64,
    #[serde(rename = "cacheCreationInputTokens", default)]
    cache_write: u64,
}

#[derive(Deserialize)]
struct DailyActivity {
    date: String,
}

pub fn load_history() -> History {
    let Some(c) = fs::read(claude_home().join("stats-cache.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<StatsCache>(&b).ok())
    else {
        return History::default();
    };
    let date = |s: &str| chrono::NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok();
    let mut h = History {
        until: c.last.as_deref().and_then(date),
        first: c.first.as_deref().and_then(date),
        sessions: c.sessions,
        days: c.daily.iter().filter_map(|d| date(&d.date)).collect(),
        ..Default::default()
    };
    for (id, m) in &c.models {
        h.per_model.push((id.clone(), [m.input, m.output, m.cache_read, m.cache_write]));
        h.tok[IN] += m.input;
        h.tok[OUT] += m.output;
        h.tok[CR] += m.cache_read;
        h.tok[CW] += m.cache_write;
    }
    h
}

#[derive(Default)]
pub struct Data {
    pub history: History,
    /// Sorted by time, one per message id.
    pub msgs: Vec<Msg>,
    pub models: Vec<String>,
    pub projects: Vec<String>,
}

#[derive(Default)]
pub struct Progress {
    pub total: AtomicUsize,
    pub done: AtomicUsize,
    pub full_rescan: AtomicBool,
}

#[derive(Deserialize)]
struct LogLine {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    cwd: Option<String>,
    #[serde(rename = "sessionId")]
    session_id: Option<String>,
    message: Option<LogMsg>,
}

#[derive(Deserialize)]
struct LogMsg {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_creation: Option<CacheCreation>,
    speed: Option<String>,
    inference_geo: Option<String>,
}

#[derive(Deserialize)]
struct CacheCreation {
    ephemeral_1h_input_tokens: Option<u64>,
}

pub fn claude_home() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".claude"))
}

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

fn cache_path() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| home().join(".cache"))
        .join("claude-usage")
        .join("cache.bin")
}

fn load_cache() -> Cache {
    let Ok(b) = fs::read(cache_path()) else {
        return Cache { version: CACHE_VERSION, ..Default::default() };
    };
    if let Ok(c) = bincode::deserialize::<Cache>(&b)
        && c.version == CACHE_VERSION
    {
        return c;
    }
    if let Ok(old) = bincode::deserialize::<v1::Cache>(&b)
        && old.version == 1
    {
        return migrate_v1(old);
    }
    Cache { version: CACHE_VERSION, ..Default::default() }
}

/// Keeps every record. Files that still exist are read again from the start, so they get
/// the new fields; deleted files keep their records with the 1-hour default.
fn migrate_v1(old: v1::Cache) -> Cache {
    let files = old
        .files
        .into_iter()
        .map(|(path, e)| {
            let entry = if path.exists() {
                FileEntry::default()
            } else {
                FileEntry {
                    size: e.size,
                    offset: e.offset,
                    cwd: e.cwd,
                    session: e.session,
                    models: e.models,
                    recs: e
                        .recs
                        .into_iter()
                        .map(|r| RawRec {
                            id: r.id,
                            ts: r.ts,
                            model: r.model,
                            tok: r.tok,
                            cw1h: r.tok[CW],
                            flags: 0,
                        })
                        .collect(),
                }
            };
            (path, entry)
        })
        .collect();
    Cache { version: CACHE_VERSION, files }
}

fn save_cache(c: &Cache) {
    let p = cache_path();
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(b) = bincode::serialize(c) {
        let tmp = p.with_extension("tmp");
        if fs::write(&tmp, b).is_ok() {
            let _ = fs::rename(tmp, p);
        }
    }
}

fn list_jsonl(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => list_jsonl(&p, out),
            Ok(t) if t.is_file() && p.extension().is_some_and(|x| x == "jsonl") => out.push(p),
            _ => {}
        }
    }
}

fn hash(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn parse_line(line: &[u8], e: &mut FileEntry) {
    let finder = memchr::memmem::find;
    if finder(line, br#""type":"assistant""#).is_none() || finder(line, br#""usage""#).is_none() {
        return;
    }
    let Ok(l) = serde_json::from_slice::<LogLine>(line) else { return };
    if l.kind.as_deref() != Some("assistant") {
        return;
    }
    let Some(m) = l.message else { return };
    let (Some(id), Some(u), Some(ts)) = (m.id, m.usage, l.timestamp) else { return };
    let model = m.model.unwrap_or_default();
    if model.is_empty() || model.starts_with('<') {
        return;
    }
    let tok = [
        u.input_tokens.unwrap_or(0),
        u.output_tokens.unwrap_or(0),
        u.cache_read_input_tokens.unwrap_or(0),
        u.cache_creation_input_tokens.unwrap_or(0),
    ];
    if tok.iter().all(|&t| t == 0) {
        return;
    }
    let Ok(ts) = chrono::DateTime::parse_from_rfc3339(&ts) else { return };
    if e.cwd.is_empty() {
        e.cwd = l.cwd.unwrap_or_default();
    }
    if e.session.is_empty() {
        e.session = l.session_id.unwrap_or_default();
    }
    let mi = match e.models.iter().position(|x| *x == model) {
        Some(i) => i,
        None => {
            e.models.push(model);
            e.models.len() - 1
        }
    };
    // Without the TTL split, count the write as 1-hour: what Claude Code uses.
    let cw1h =
        u.cache_creation.map_or(tok[CW], |c| c.ephemeral_1h_input_tokens.unwrap_or(0).min(tok[CW]));
    let mut flags = 0;
    if u.speed.as_deref() == Some("fast") {
        flags |= FAST;
    }
    if u.inference_geo.as_deref() == Some("us") {
        flags |= US_ONLY;
    }
    e.recs.push(RawRec { id: hash(&id), ts: ts.timestamp(), model: mi as u16, tok, cw1h, flags });
}

/// Reads new complete lines. Returns true when the entry changed.
fn update_entry(path: &Path, e: &mut FileEntry) -> Result<bool> {
    let size = fs::metadata(path)?.len();
    if size == e.size {
        return Ok(false);
    }
    if size < e.offset {
        *e = FileEntry::default();
    }
    let mut f = fs::File::open(path)?;
    f.seek(SeekFrom::Start(e.offset))?;
    let mut r = BufReader::with_capacity(1 << 20, f);
    let mut buf = Vec::new();
    let before = e.recs.len();
    loop {
        buf.clear();
        let n = r.read_until(b'\n', &mut buf)?;
        if n == 0 || buf.last() != Some(&b'\n') {
            break; // end, or a line that is still being written
        }
        e.offset += n as u64;
        parse_line(&buf, e);
    }
    e.size = size;
    Ok(e.recs.len() != before)
}

fn scan(cache: &mut Cache, root: &Path, progress: &Progress) -> bool {
    let mut paths = Vec::new();
    list_jsonl(root, &mut paths);
    progress.total.store(paths.len(), Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);
    let mut entries: Vec<(PathBuf, FileEntry)> = paths
        .into_iter()
        .map(|p| {
            let e = cache.files.remove(&p).unwrap_or_default();
            (p, e)
        })
        .collect();
    // Claude Code deletes logs after `cleanupPeriodDays` (default 30). Entries for deleted
    // files stay in the cache, so the all-time totals keep them.
    let archived = std::mem::take(&mut cache.files);
    let changed = AtomicBool::new(false);
    entries.par_iter_mut().for_each(|(p, e)| {
        if update_entry(p, e).unwrap_or(false) {
            changed.store(true, Ordering::Relaxed);
        }
        progress.done.fetch_add(1, Ordering::Relaxed);
    });
    cache.files = archived;
    cache.files.extend(entries);
    changed.into_inner()
}

/// "claude-opus-5-5" -> "Opus 5.5", "claude-sonnet-4-5-20250929" -> "Sonnet 4.5".
pub fn model_name(id: &str) -> String {
    let id = id.strip_prefix("claude-").unwrap_or(id);
    let mut words = Vec::new();
    let mut nums = Vec::new();
    for p in id.split('-') {
        if p.chars().all(|c| c.is_ascii_digit()) {
            if p.len() < 8 {
                nums.push(p);
            }
        } else {
            let mut c = p.chars();
            if let Some(f) = c.next() {
                words.push(f.to_uppercase().collect::<String>() + c.as_str());
            }
        }
    }
    let mut s = words.join(" ");
    if !nums.is_empty() {
        s.push(' ');
        s.push_str(&nums.join("."));
    }
    s
}

/// A readable project name for a working directory: the git repo name where there is one.
fn project_name(cwd: &str, home: &Path) -> String {
    let cwd = cwd.split("/.claude/worktrees/").next().unwrap_or(cwd);
    if cwd.is_empty() {
        return "unknown".into();
    }
    if cwd.starts_with("/private/tmp") || cwd.starts_with("/tmp") {
        return "scratch".into();
    }
    let p = Path::new(cwd);
    if p == home {
        return "~ home".into();
    }
    let mut cur = Some(p);
    while let Some(d) = cur {
        if d == home || d.parent().is_none() {
            break;
        }
        if d.join(".git").exists() {
            return d.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        }
        cur = d.parent();
    }
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| cwd.into())
}

fn build(cache: &Cache) -> Data {
    let home = home();
    let mut d = Data { history: load_history(), ..Default::default() };
    let mut model_ix: HashMap<String, u16> = HashMap::new();
    let mut proj_ix: HashMap<String, u16> = HashMap::new();
    let mut cwd_proj: HashMap<&str, u16> = HashMap::new();
    let mut sess_ix: HashMap<&str, u32> = HashMap::new();
    let mut seen: HashSet<u64> = HashSet::new();
    for e in cache.files.values() {
        if e.recs.is_empty() {
            continue;
        }
        let proj = *cwd_proj.entry(e.cwd.as_str()).or_insert_with(|| {
            let name = project_name(&e.cwd, &home);
            let n = proj_ix.len() as u16;
            *proj_ix.entry(name.clone()).or_insert_with(|| {
                d.projects.push(name);
                n
            })
        });
        let n = sess_ix.len() as u32;
        let sess = *sess_ix.entry(e.session.as_str()).or_insert(n);
        let local: Vec<u16> = e
            .models
            .iter()
            .map(|m| {
                let name = model_name(m);
                let n = model_ix.len() as u16;
                *model_ix.entry(name.clone()).or_insert_with(|| {
                    d.models.push(name);
                    n
                })
            })
            .collect();
        for r in &e.recs {
            if seen.insert(r.id) {
                d.msgs.push(Msg {
                    ts: r.ts,
                    model: local[r.model as usize],
                    project: proj,
                    session: sess,
                    tok: r.tok,
                    cw1h: r.cw1h,
                    flags: r.flags,
                });
            }
        }
    }
    d.msgs.sort_by_key(|m| m.ts);
    d
}

pub struct Scanner {
    pub rx: Receiver<Arc<Data>>,
    pub progress: Arc<Progress>,
}

impl Scanner {
    pub fn spawn() -> Scanner {
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        std::thread::spawn(move || {
            let root = claude_home().join("projects");
            let mut cache = load_cache();
            let mut last_save = Instant::now();
            let mut dirty = false;
            let mut first = true;
            loop {
                if p.full_rescan.swap(false, Ordering::Relaxed) {
                    // Re-read files that still exist; keep the archive of deleted ones.
                    for (path, e) in cache.files.iter_mut() {
                        if path.exists() {
                            *e = FileEntry::default();
                        }
                    }
                    first = true;
                }
                let changed = scan(&mut cache, &root, &p);
                if changed || first {
                    dirty |= changed;
                    if tx.send(Arc::new(build(&cache))).is_err() {
                        break;
                    }
                }
                if dirty && (first || last_save.elapsed() > Duration::from_secs(30)) {
                    save_cache(&cache);
                    last_save = Instant::now();
                    dirty = false;
                }
                first = false;
                for _ in 0..20 {
                    if p.full_rescan.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        Scanner { rx, progress }
    }

    /// One blocking scan, for --snapshot.
    pub fn once() -> Data {
        let mut cache = load_cache();
        let changed = scan(&mut cache, &claude_home().join("projects"), &Progress::default());
        if changed {
            save_cache(&cache);
        }
        build(&cache)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(model_name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_name("claude-sonnet-4-5-20250929"), "Sonnet 4.5");
        assert_eq!(model_name("claude-fable-5-2"), "Fable 5.2");
    }

    #[test]
    fn parses_and_skips() {
        let mut e = FileEntry::default();
        let ok = br#"{"type":"assistant","timestamp":"2026-11-29T18:05:51.149Z","cwd":"/x","sessionId":"s","message":{"id":"m1","model":"claude-opus-5-5","content":[{"type":"text","text":"\"usage\""}],"usage":{"input_tokens":2,"output_tokens":474,"cache_read_input_tokens":25473,"cache_creation_input_tokens":18373}}}"#;
        parse_line(ok, &mut e);
        parse_line(br#"{"type":"user","message":{"content":"usage"}}"#, &mut e);
        parse_line(br#"{"type":"assistant","timestamp":"2026-11-29T18:05:51Z","message":{"id":"m2","model":"<synthetic>","usage":{"output_tokens":1}}}"#, &mut e);
        assert_eq!(e.recs.len(), 1);
        assert_eq!(e.recs[0].tok, [2, 474, 25473, 18373]);
        assert_eq!(e.cwd, "/x");
        assert_eq!(e.recs[0].cw1h, 18373, "no TTL split in the line: count as 1-hour");
    }

    #[test]
    fn ttl_split_and_flags() {
        let mut e = FileEntry::default();
        let line = br#"{"type":"assistant","timestamp":"2026-11-29T18:05:51Z","message":{"id":"m3","model":"claude-opus-5-5","usage":{"input_tokens":1,"output_tokens":2,"cache_read_input_tokens":3,"cache_creation_input_tokens":100,"cache_creation":{"ephemeral_5m_input_tokens":60,"ephemeral_1h_input_tokens":40},"speed":"fast","inference_geo":"us"}}}"#;
        parse_line(line, &mut e);
        assert_eq!(e.recs[0].cw1h, 40);
        assert_eq!(e.recs[0].flags, FAST | US_ONLY);
    }
}
