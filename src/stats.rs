//! Numbers for the views, computed once per data change or range change.

use crate::data::{CR, CW, Data, FAST, IN, Msg, OUT, model_name};
use crate::pricing::{self, Price};
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use std::collections::{HashMap, HashSet};

pub const HEAT_WEEKS: usize = 13;

pub struct DayRow {
    pub date: NaiveDate,
    pub tok: [u64; 4],
    pub msgs: u64,
    pub sessions: usize,
}

pub struct Share {
    pub name: String,
    pub pct: f64,
}

pub struct Row {
    pub name: String,
    pub model: String,
    pub tok: [u64; 4],
    pub msgs: u64,
    pub sessions: usize,
    pub last: i64,
}

pub struct Recent {
    pub ts: i64,
    pub model: String,
    pub project: String,
    pub ctx: u64,
    pub cache_pct: f64,
    pub out: u64,
}

pub struct Pace {
    /// Tokens per minute in 10-minute bins from the window start to now.
    pub bins: Vec<f64>,
    pub now_rate: f64,
    pub avg_rate: f64,
    pub total: u64,
}

pub struct Stats {
    pub range: usize,
    pub days: Vec<DayRow>,
    pub model_series: Vec<(String, Vec<f64>)>,
    pub model_share: Vec<Share>,
    pub project_share: Vec<Share>,
    pub peak: (u64, NaiveDate),
    pub today: [u64; 4],
    pub today_msgs: u64,
    pub today_sessions: usize,
    pub avg_out: f64,
    pub heat_start: NaiveDate,
    pub heat: Vec<u64>,
    pub streak: usize,
    pub recent: Vec<Recent>,
    pub active_sessions: usize,
    pub projects: Vec<Row>,
    pub sessions: Vec<Row>,
    pub total_msgs: usize,
    pub all_tok: [u64; 4],
    pub all_sessions: usize,
    pub first_day: Option<NaiveDate>,
    pub active_days: usize,
    /// Days with no data at all: after stats-cache.json stops and before the oldest log.
    pub gap: Option<(NaiveDate, NaiveDate)>,
    pub usage: Usage,
}

pub struct ModelCost {
    pub name: String,
    pub tok: [u64; 4],
    pub cw1h: u64,
    pub msgs: u64,
    pub price: Option<Price>,
    pub cost: f64,
}

/// The Usage tab: tokens in depth and the API-equivalent cost for the range.
pub struct Usage {
    pub models: Vec<ModelCost>,
    pub total: f64,
    /// Cost by token kind: input, output, cache read, cache write.
    pub parts: [f64; 4],
    pub per_day: Vec<f64>,
    pub projects: Vec<(String, f64)>,
    pub saving: f64,
    pub hit_pct: f64,
    pub unpriced_msgs: u64,
    pub fast_msgs: u64,
    pub all_time: f64,
    /// All time includes stats-cache.json totals, priced without the TTL split.
    pub all_time_estimated: bool,
}

pub fn day_of(ts: i64) -> NaiveDate {
    Local.timestamp_opt(ts, 0).single().map(|d| d.date_naive()).unwrap_or_default()
}

fn start_ts(d: NaiveDate) -> i64 {
    Local
        .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
        .earliest()
        .map(|t| t.timestamp())
        .unwrap_or(0)
}

/// Tokens that count against a limit, as far as the logs can tell: everything but cache reads.
pub fn billable(m: &Msg) -> u64 {
    m.tok[IN] + m.tok[OUT] + m.tok[CW]
}

fn from(msgs: &[Msg], ts: i64) -> &[Msg] {
    &msgs[msgs.partition_point(|m| m.ts < ts)..]
}

fn add(a: &mut [u64; 4], b: &[u64; 4]) {
    for i in 0..4 {
        a[i] += b[i];
    }
}

pub fn compute(d: &Data, now: i64, range: usize) -> Stats {
    let today = day_of(now);
    let first = today - Duration::days(range as i64 - 1);
    let in_range = from(&d.msgs, start_ts(first));

    let mut days: Vec<DayRow> = (0..range)
        .map(|i| DayRow {
            date: first + Duration::days(i as i64),
            tok: [0; 4],
            msgs: 0,
            sessions: 0,
        })
        .collect();
    let mut day_sess: Vec<HashSet<u32>> = vec![HashSet::new(); range];
    let mut model_out: HashMap<u16, Vec<u64>> = HashMap::new();
    let mut proj: HashMap<u16, (Row, HashSet<u32>)> = HashMap::new();
    let mut sess: HashMap<u32, (Row, HashMap<u16, u64>)> = HashMap::new();
    let mut total_out = 0u64;
    for m in in_range {
        let di = (day_of(m.ts) - first).num_days();
        if di < 0 || di as usize >= range {
            continue;
        }
        let di = di as usize;
        add(&mut days[di].tok, &m.tok);
        days[di].msgs += 1;
        day_sess[di].insert(m.session);
        model_out.entry(m.model).or_insert_with(|| vec![0; range])[di] += m.tok[OUT];
        total_out += m.tok[OUT];
        let pname = &d.projects[m.project as usize];
        let p = proj.entry(m.project).or_insert_with(|| {
            (
                Row {
                    name: pname.clone(),
                    model: String::new(),
                    tok: [0; 4],
                    msgs: 0,
                    sessions: 0,
                    last: 0,
                },
                HashSet::new(),
            )
        });
        add(&mut p.0.tok, &m.tok);
        p.0.msgs += 1;
        p.0.last = p.0.last.max(m.ts);
        p.1.insert(m.session);
        let s = sess.entry(m.session).or_insert_with(|| {
            (
                Row {
                    name: pname.clone(),
                    model: String::new(),
                    tok: [0; 4],
                    msgs: 0,
                    sessions: 1,
                    last: 0,
                },
                HashMap::new(),
            )
        });
        add(&mut s.0.tok, &m.tok);
        s.0.msgs += 1;
        s.0.last = s.0.last.max(m.ts);
        *s.1.entry(m.model).or_default() += m.tok[OUT];
    }
    for (row, set) in days.iter_mut().zip(&day_sess) {
        row.sessions = set.len();
    }

    let mut models: Vec<(u16, Vec<u64>)> = model_out.into_iter().collect();
    models.sort_by_key(|(_, v)| std::cmp::Reverse(v.iter().sum::<u64>()));
    let pct = |v: u64| if total_out > 0 { v as f64 * 100.0 / total_out as f64 } else { 0.0 };
    let model_share = models
        .iter()
        .take(4)
        .map(|(id, v)| Share { name: d.models[*id as usize].clone(), pct: pct(v.iter().sum()) })
        .collect();
    let model_series = models
        .iter()
        .take(4)
        .map(|(id, v)| (d.models[*id as usize].clone(), v.iter().map(|&x| x as f64).collect()))
        .collect();

    let mut projects: Vec<Row> = proj
        .into_values()
        .map(|(mut r, s)| {
            r.sessions = s.len();
            r
        })
        .collect();
    projects.sort_by_key(|r| std::cmp::Reverse(r.tok[OUT]));
    let mut project_share: Vec<Share> = projects
        .iter()
        .take(4)
        .map(|r| Share { name: r.name.clone(), pct: pct(r.tok[OUT]) })
        .collect();
    if projects.len() > 4 {
        let rest: u64 = projects[4..].iter().map(|r| r.tok[OUT]).sum();
        project_share.push(Share { name: "other".into(), pct: pct(rest) });
    }

    let mut sessions: Vec<Row> = sess
        .into_values()
        .map(|(mut r, by_model)| {
            if let Some((m, _)) = by_model.into_iter().max_by_key(|(_, v)| *v) {
                r.model = d.models[m as usize].clone();
            }
            r
        })
        .collect();
    sessions.sort_by_key(|r| std::cmp::Reverse(r.last));

    let peak = days.iter().map(|r| (r.tok[OUT], r.date)).max_by_key(|x| x.0).unwrap_or((0, today));

    // Today against the 30 days before it, independent of the range.
    let t0 = start_ts(today);
    let mut td = [0u64; 4];
    let mut tmsgs = 0;
    let mut tsess = HashSet::new();
    for m in from(&d.msgs, t0) {
        add(&mut td, &m.tok);
        tmsgs += 1;
        tsess.insert(m.session);
    }
    let prev: u64 = from(&d.msgs, start_ts(today - Duration::days(30)))
        .iter()
        .take_while(|m| m.ts < t0)
        .map(|m| m.tok[OUT])
        .sum();

    // Heatmap: whole weeks, Monday first, last column is this week.
    let heat_start = today
        - Duration::days(today.weekday().num_days_from_monday() as i64)
        - Duration::weeks(HEAT_WEEKS as i64 - 1);
    let mut heat = vec![0u64; HEAT_WEEKS * 7];
    for m in from(&d.msgs, start_ts(heat_start)) {
        let i = (day_of(m.ts) - heat_start).num_days();
        if i >= 0 && (i as usize) < heat.len() {
            heat[i as usize] += m.tok[OUT];
        }
    }
    let ti = (today - heat_start).num_days() as usize;
    let mut i = if heat[ti] == 0 && ti > 0 { ti - 1 } else { ti };
    let mut streak = 0;
    while heat[i] > 0 {
        streak += 1;
        if i == 0 {
            break;
        }
        i -= 1;
    }

    let recent = d
        .msgs
        .iter()
        .rev()
        .take(30)
        .map(|m| {
            let ctx = m.tok[IN] + m.tok[CR] + m.tok[CW];
            Recent {
                ts: m.ts,
                model: d.models[m.model as usize].clone(),
                project: d.projects[m.project as usize].clone(),
                ctx,
                cache_pct: if ctx > 0 { m.tok[CR] as f64 * 100.0 / ctx as f64 } else { 0.0 },
                out: m.tok[OUT],
            }
        })
        .collect();
    // All time = stats-cache.json up to its last day + logs after it.
    let h = &d.history;
    let mut all_tok = h.tok;
    let mut all_days: HashSet<NaiveDate> = h.days.iter().copied().collect();
    let mut all_sess = HashSet::new();
    let after = h.until.map_or(i64::MIN, |u| start_ts(u + Duration::days(1)));
    for m in from(&d.msgs, after) {
        add(&mut all_tok, &m.tok);
        all_days.insert(day_of(m.ts));
        all_sess.insert(m.session);
    }
    let log_first = d.msgs.first().map(|m| day_of(m.ts));
    let gap = match (h.until, log_first) {
        (Some(u), Some(l)) if l > u + Duration::days(1) => {
            Some((u + Duration::days(1), l - Duration::days(1)))
        }
        _ => None,
    };
    let active_sessions =
        from(&d.msgs, now - 600).iter().map(|m| m.session).collect::<HashSet<_>>().len();

    Stats {
        range,
        days,
        model_series,
        model_share,
        project_share,
        peak,
        today: td,
        today_msgs: tmsgs,
        today_sessions: tsess.len(),
        avg_out: prev as f64 / 30.0,
        heat_start,
        heat,
        streak,
        recent,
        active_sessions,
        projects,
        sessions,
        total_msgs: in_range.len(),
        all_tok,
        all_sessions: h.sessions as usize + all_sess.len(),
        first_day: h.first.or(log_first),
        active_days: all_days.len(),
        gap,
        usage: usage(d, in_range, first, range, after),
    }
}

fn usage(d: &Data, in_range: &[Msg], first: NaiveDate, range: usize, after_history: i64) -> Usage {
    let prices: Vec<Option<Price>> = d.models.iter().map(|m| pricing::price(m)).collect();
    let mut models: Vec<ModelCost> = d
        .models
        .iter()
        .zip(&prices)
        .map(|(n, p)| ModelCost {
            name: n.clone(),
            tok: [0; 4],
            cw1h: 0,
            msgs: 0,
            price: *p,
            cost: 0.0,
        })
        .collect();
    let mut parts = [0.0; 4];
    let mut per_day = vec![0.0; range];
    let mut proj: HashMap<u16, f64> = HashMap::new();
    let (mut saving, mut unpriced, mut fast) = (0.0, 0, 0);
    let (mut read, mut prompt) = (0u64, 0u64);
    for m in in_range {
        let mc = &mut models[m.model as usize];
        add(&mut mc.tok, &m.tok);
        mc.cw1h += m.cw1h;
        mc.msgs += 1;
        read += m.tok[CR];
        prompt += m.tok[IN] + m.tok[CR] + m.tok[CW];
        if m.flags & FAST != 0 {
            fast += 1;
        }
        let Some(pr) = prices[m.model as usize] else {
            unpriced += 1;
            continue;
        };
        let c = pricing::cost_parts(m, &pr);
        let sum: f64 = c.iter().sum();
        for i in 0..4 {
            parts[i] += c[i];
        }
        mc.cost += sum;
        saving += pricing::cache_saving(m, &pr);
        *proj.entry(m.project).or_default() += sum;
        let di = (day_of(m.ts) - first).num_days();
        if di >= 0 && (di as usize) < range {
            per_day[di as usize] += sum;
        }
    }
    models.retain(|m| m.msgs > 0);
    models.sort_by(|a, b| b.cost.total_cmp(&a.cost).then(b.msgs.cmp(&a.msgs)));
    let mut projects: Vec<(String, f64)> =
        proj.into_iter().map(|(p, c)| (d.projects[p as usize].clone(), c)).collect();
    projects.sort_by(|a, b| b.1.total_cmp(&a.1));
    if projects.len() > 5 {
        let rest: f64 = projects[4..].iter().map(|p| p.1).sum();
        projects.truncate(4);
        projects.push(("other".into(), rest));
    }

    // All time = stats-cache.json per model + logs after it.
    let mut all_time = 0.0;
    for (id, tok) in &d.history.per_model {
        if let Some(pr) = pricing::price(&model_name(id)) {
            all_time += pricing::history_cost(tok, &pr);
        }
    }
    for m in from(&d.msgs, after_history) {
        if let Some(pr) = prices[m.model as usize] {
            all_time += pricing::cost_parts(m, &pr).iter().sum::<f64>();
        }
    }

    Usage {
        models,
        total: parts.iter().sum(),
        parts,
        per_day,
        projects,
        saving,
        hit_pct: if prompt > 0 { read as f64 * 100.0 / prompt as f64 } else { 0.0 },
        unpriced_msgs: unpriced,
        fast_msgs: fast,
        all_time,
        all_time_estimated: !d.history.per_model.is_empty(),
    }
}

/// Use in the 5-hour window. Without a known reset time, the last 5 hours.
pub fn pace(d: &Data, now: i64, window_start: Option<i64>) -> Pace {
    let start = window_start.filter(|&s| s < now).unwrap_or(now - 5 * 3600);
    let msgs = from(&d.msgs, start);
    let nbins = (((now - start) / 600) + 1).max(1) as usize;
    let mut bins = vec![0f64; nbins];
    let mut total = 0;
    let mut last10 = 0;
    for m in msgs {
        let b = billable(m);
        total += b;
        let i = ((m.ts - start) / 600).clamp(0, nbins as i64 - 1) as usize;
        bins[i] += b as f64 / 10.0;
        if m.ts >= now - 600 {
            last10 += b;
        }
    }
    let mins = ((now - start) as f64 / 60.0).max(1.0);
    Pace { bins, now_rate: last10 as f64 / 10.0, avg_rate: total as f64 / mins, total }
}
