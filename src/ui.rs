//! Layout follows the v4 plan picture. Panels: surface fill, brass rule on top with a copper
//! label, no box border. One green point per view: the active-sessions dot in the footer.

use crate::app::{App, RANGES, VIEWS};
use crate::data::{CR, CW, IN, OUT};
use crate::limits::Window;
use crate::pricing::{PRICES_DATE, Price};
use crate::stats::{HEAT_WEEKS, Row as StatRow, Stats};
use crate::theme as t;
use chrono::{Duration, Local, TimeZone};
use ratatui::layout::Constraint::{Fill, Length, Min};
use ratatui::prelude::*;
use ratatui::symbols::Marker;
use ratatui::widgets::*;
use std::sync::atomic::Ordering;
use tui_big_text::{BigText, PixelSize};

fn st(c: Color) -> Style {
    Style::new().fg(c)
}

// ---------- formatting ----------

pub fn tok(n: f64) -> String {
    let n = n.max(0.0);
    if n < 1_000.0 {
        format!("{n:.0}")
    } else if n < 10_000.0 {
        format!("{:.1} k", n / 1e3)
    } else if n < 1e6 {
        format!("{:.0} k", n / 1e3)
    } else if n < 1e9 {
        format!("{:.1} M", n / 1e6)
    } else {
        format!("{:.1} B", n / 1e9)
    }
}

fn tk(n: u64) -> String {
    tok(n as f64)
}

fn int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn countdown(secs: i64) -> String {
    let m = (secs.max(0) + 59) / 60;
    if m < 60 {
        format!("{m} min")
    } else if m < 24 * 60 {
        format!("{} h {} min", m / 60, m % 60)
    } else {
        format!("{} d {} h", m / 1440, (m % 1440) / 60)
    }
}

/// "21:00" today, "Thu 09:00" within a week, else "25 Nov 09:12".
fn when(ts: i64, now: i64) -> String {
    let (Some(d), Some(n)) =
        (Local.timestamp_opt(ts, 0).single(), Local.timestamp_opt(now, 0).single())
    else {
        return "?".into();
    };
    let days = (d.date_naive() - n.date_naive()).num_days();
    if days == 0 {
        d.format("%H:%M").to_string()
    } else if days.abs() < 7 {
        d.format("%a %H:%M").to_string()
    } else {
        d.format("%-d %b %H:%M").to_string()
    }
}

fn pad_between(left: Vec<Span<'static>>, right: Vec<Span<'static>>, width: u16) -> Line<'static> {
    let used: usize = left.iter().chain(&right).map(|s| s.width()).sum();
    let gap = (width as usize).saturating_sub(used).max(1);
    let mut v = left;
    v.push(Span::raw(" ".repeat(gap)));
    v.extend(right);
    Line::from(v)
}

// ---------- frame ----------

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    f.render_widget(Block::new().style(Style::new().bg(t::bg()).fg(t::fg2())), area);
    let outer = area.inner(Margin { horizontal: 2, vertical: 1 });
    let [head, _, body, _, foot] =
        Layout::vertical([Length(1), Length(1), Min(0), Length(1), Length(1)]).areas(outer);
    header(f, head, app);
    let stats = app.stats.clone();
    match stats {
        None => loading(f, body, app),
        Some(s) => match app.view {
            0 => overview(f, body, app, &s),
            1 => days(f, body, app, &s),
            2 => rows_view(f, body, app, &s, 1),
            3 => rows_view(f, body, app, &s, 2),
            _ => usage_view(f, body, app, &s),
        },
    }
    footer(f, foot, app);
}

fn header(f: &mut Frame, area: Rect, app: &App) {
    let mut left = vec![
        Span::styled("claude usage", st(t::fg())),
        Span::styled(" · ", st(t::copper())),
        Span::styled("nordbye", st(t::fg3())),
        Span::raw("     "),
    ];
    for (i, name) in VIEWS.iter().enumerate() {
        let s = if i == app.view {
            st(t::fg()).add_modifier(Modifier::UNDERLINED).underline_color(t::brass())
        } else {
            st(t::fg3())
        };
        left.push(Span::styled(name.to_uppercase(), s));
        left.push(Span::raw("   "));
    }
    let now = Local::now();
    let right = vec![
        Span::styled(format!("{} DAYS", app.range()), st(t::fg3())),
        Span::raw("   "),
        Span::styled(app.limits.current.label().to_string(), st(t::fg3())),
        Span::raw("   "),
        Span::styled(now.format("%a %-d %b  ").to_string(), st(t::fg3())),
        Span::styled(now.format("%H:%M").to_string(), st(t::fg())),
    ];
    f.render_widget(Paragraph::new(pad_between(left, right, area.width)), area);
}

fn footer(f: &mut Frame, area: Rect, app: &App) {
    let mut left = Vec::new();
    for (k, d) in [
        ("q", "quit"),
        ("tab", "view"),
        ("1-5", "jump"),
        ("← →", "7 d / 30 d / 90 d"),
        ("↑ ↓", "scroll"),
        ("r", "rescan"),
    ] {
        left.push(Span::styled(k, st(t::fg())));
        left.push(Span::styled(format!(" {d}    "), st(t::fg3())));
    }
    let n = app.stats.as_ref().map_or(0, |s| s.active_sessions);
    let right = if n > 0 {
        vec![
            Span::styled("● ", st(t::lit())),
            Span::styled(
                format!("{n} session{} active", if n == 1 { "" } else { "s" }),
                st(t::fg2()),
            ),
        ]
    } else {
        vec![Span::styled("○ no active sessions", st(t::fg3()))]
    };
    f.render_widget(Paragraph::new(pad_between(left, right, area.width)), area);
}

fn loading(f: &mut Frame, area: Rect, app: &App) {
    let total = app.progress.total.load(Ordering::Relaxed);
    let done = app.progress.done.load(Ordering::Relaxed);
    let inner = panel(
        f,
        Rect { height: 6.min(area.height), width: area.width.min(70), ..area },
        "Reading logs",
        None,
    );
    let pct = if total > 0 { done as f64 * 100.0 / total as f64 } else { 0.0 };
    let lines = vec![
        Line::styled("Reading Claude Code logs in ~/.claude/projects", st(t::fg2())),
        Line::styled(format!("{} of {} files", int(done as u64), int(total as u64)), st(t::fg3())),
        Line::default(),
        gauge(inner.width, pct, t::copper()),
    ];
    f.render_widget(Paragraph::new(lines), inner);
}

/// Surface fill with a brass rule on top that carries the label. Returns the inner area.
fn panel(f: &mut Frame, area: Rect, title: &str, right: Option<String>) -> Rect {
    let mut b = Block::new()
        .borders(Borders::TOP)
        .border_style(st(t::brass()))
        .style(Style::new().bg(t::surface()).fg(t::fg2()))
        .title(Line::from(vec![
            Span::styled("─ ", st(t::brass())),
            Span::styled(format!("{} ", title.to_uppercase()), st(t::copper())),
        ]))
        .padding(Padding::new(1, 1, 0, 0));
    if let Some(r) = right {
        b = b.title_top(
            Line::from(vec![
                Span::styled(format!(" {r} "), st(t::fg3())),
                Span::styled("─", st(t::brass())),
            ])
            .right_aligned(),
        );
    }
    let inner = b.inner(area);
    f.render_widget(b, area);
    inner
}

fn gauge(width: u16, pct: f64, color: Color) -> Line<'static> {
    let w = width as usize;
    let filled = ((pct.clamp(0.0, 100.0) / 100.0) * w as f64).round() as usize;
    Line::from(vec![
        Span::styled("━".repeat(filled), st(color)),
        Span::styled("━".repeat(w - filled), st(t::line())),
    ])
}

fn kv(label: &str, mid: &str, value: String, width: u16, vstyle: Style) -> Line<'static> {
    pad_between(
        vec![
            Span::styled(format!("{label:<12}"), st(t::fg2())),
            Span::styled(mid.to_string(), st(t::fg3())),
        ],
        vec![Span::styled(value, vstyle)],
        width,
    )
}

// ---------- overview ----------

fn overview(f: &mut Frame, area: Rect, app: &App, s: &Stats) {
    let [r0, r1, r2, r3] =
        Layout::vertical([Length(10), Length(14), Fill(3), Fill(2)]).spacing(1).areas(area);
    all_time_panel(f, r0, s);
    let [a, b, c] = Layout::horizontal([Fill(25), Fill(18), Fill(17)]).spacing(2).areas(r1);
    limits_panel(f, a, app);
    pace_panel(f, b, app);
    today_panel(f, c, s);
    if area.width >= 110 {
        let [l, r] = Layout::horizontal([Fill(17), Length(46)]).spacing(2).areas(r2);
        chart_panel(f, l, s);
        heat_panel(f, r, s);
    } else {
        chart_panel(f, r2, s);
    }
    let [l, r] = Layout::horizontal([Fill(17), Fill(10)]).spacing(2).areas(r3);
    recent_panel(f, l, s);
    projects_panel(f, r, s);
}

fn all_time_panel(f: &mut Frame, area: Rect, s: &Stats) {
    let mut right =
        s.first_day.map(|d| format!("since {}", d.format("%-d %b %Y"))).unwrap_or_default();
    if let Some((a, b)) = s.gap {
        right.push_str(&format!(" · no data {}–{}", a.format("%-d %b"), b.format("%-d %b")));
    }
    let inner = panel(f, area, "All time", Some(right));
    let [_, numbers, _, bar, legend] =
        Layout::vertical([Length(1), Length(5), Length(1), Length(1), Length(1)]).areas(inner);

    let total: u64 = s.all_tok.iter().sum();
    let cols = [
        ("ALL TOKENS", tk(total), t::fg()),
        ("OUTPUT", tk(s.all_tok[OUT]), t::copper()),
        ("ACTIVE DAYS", int(s.active_days as u64), t::fg()),
        ("SESSIONS", int(s.all_sessions as u64), t::fg()),
    ];
    let areas = Layout::horizontal([Fill(1); 4]).spacing(3).split(numbers);
    for ((label, value, color), a) in cols.into_iter().zip(areas.iter()) {
        let [big, lab] = Layout::vertical([Length(4), Length(1)]).areas(*a);
        let bt = BigText::builder()
            .pixel_size(PixelSize::Quadrant)
            .style(st(color))
            .lines(vec![value.into()])
            .build();
        f.render_widget(bt, big);
        f.render_widget(Paragraph::new(Line::styled(label, st(t::fg3()))), lab);
    }

    // The total split by kind, largest first. Each part that is not zero gets at least one cell.
    let mut parts = [
        ("cache read", s.all_tok[CR], t::series(0)),
        ("cache write", s.all_tok[CW], t::series(1)),
        ("input", s.all_tok[IN], t::series(2)),
        ("output", s.all_tok[OUT], t::copper()),
    ];
    parts.sort_by_key(|p| std::cmp::Reverse(p.1));
    let w = bar.width as usize;
    let mut cells: Vec<usize> = parts
        .iter()
        .map(|p| {
            if p.1 == 0 || total == 0 {
                0
            } else {
                ((p.1 as f64 / total as f64 * w as f64).round() as usize).max(1)
            }
        })
        .collect();
    let used: usize = cells.iter().sum();
    if used != w && cells[0] > 0 {
        cells[0] = (cells[0] + w).saturating_sub(used);
    }
    let bar_spans: Vec<Span> =
        parts.iter().zip(&cells).map(|(p, &n)| Span::styled("█".repeat(n), st(p.2))).collect();
    f.render_widget(Paragraph::new(Line::from(bar_spans)), bar);

    let mut leg = Vec::new();
    for p in &parts {
        let pct = if total > 0 { p.1 as f64 * 100.0 / total as f64 } else { 0.0 };
        let pct = if pct > 0.0 && pct < 0.1 { "<0.1".to_string() } else { format!("{pct:.1}") };
        leg.push(Span::styled("■ ", st(p.2)));
        leg.push(Span::styled(format!("{} ", p.0), st(t::fg2())));
        leg.push(Span::styled(tk(p.1), st(t::fg())));
        leg.push(Span::styled(format!(" · {pct} %      "), st(t::fg3())));
    }
    f.render_widget(Paragraph::new(Line::from(leg)), legend);
}

fn limits_panel(f: &mut Frame, area: Rect, app: &App) {
    let now = chrono::Utc::now().timestamp();
    let acc = &app.limits.current;
    let inner = panel(
        f,
        area,
        "Plan limits",
        acc.saved_at.map(|x| format!("saved {}", when(x as i64, now))),
    );
    if acc.five_hour.is_none() && acc.seven_day.is_none() {
        let lines = vec![
            Line::styled("no data yet", st(t::fg())),
            Line::styled("Claude Code saves the limits the next", st(t::fg3())),
            Line::styled("time it draws the status line.", st(t::fg3())),
        ];
        f.render_widget(Paragraph::new(lines), inner);
        return;
    }
    let rows = Layout::vertical([
        Length(4),
        Length(1),
        Length(1),
        Length(1),
        Length(4),
        Length(1),
        Length(1),
        Min(0),
    ])
    .split(inner);
    window(f, &rows[0..3], "5-HOUR", acc.five_hour.as_ref(), now);
    window(f, &rows[4..7], "7-DAY", acc.seven_day.as_ref(), now);
    let mut others = vec![Line::default()];
    for o in &app.limits.others {
        let p = |w: &Option<Window>| {
            w.as_ref()
                .filter(|w| w.resets_at.is_none_or(|r| r as i64 > now))
                .and_then(|w| w.used_percentage)
                .map_or("--".into(), |v| format!("{v:.0} %"))
        };
        others.push(Line::from(vec![
            Span::styled(format!("{}  ", o.label()), st(t::fg2())),
            Span::styled(
                format!("5 h {} · 7 d {}", p(&o.five_hour), p(&o.seven_day)),
                st(t::fg3()),
            ),
        ]));
    }
    f.render_widget(Paragraph::new(others), rows[7]);
}

fn window(f: &mut Frame, rows: &[Rect], label: &str, w: Option<&Window>, now: i64) {
    let reset = w.and_then(|w| w.resets_at).map(|r| r as i64);
    let expired = reset.is_some_and(|r| r <= now);
    let pct = w.and_then(|w| w.used_percentage).filter(|_| !expired);
    let big = rows[0];
    f.render_widget(
        Paragraph::new(Line::styled(label, st(t::fg2()))),
        Rect { y: big.y + big.height - 1, height: 1, ..big },
    );
    let (txt, col) = match pct {
        Some(p) => (format!("{p:.0}%"), t::level(p)),
        None => ("--%".to_string(), t::fg3()),
    };
    let bt = BigText::builder()
        .pixel_size(PixelSize::Quadrant)
        .style(st(col))
        .lines(vec![txt.into()])
        .right_aligned()
        .build();
    f.render_widget(bt, big);
    f.render_widget(Paragraph::new(gauge(rows[1].width, pct.unwrap_or(0.0), col)), rows[1]);
    let info = match reset {
        Some(r) if expired => Line::from(vec![
            Span::styled("window reset at ", st(t::fg3())),
            Span::styled(when(r, now), st(t::fg())),
            Span::styled(" · waiting for new data", st(t::fg3())),
        ]),
        Some(r) => Line::from(vec![
            Span::styled("resets ", st(t::fg3())),
            Span::styled(when(r, now), st(t::fg())),
            Span::styled(format!(" · in {}", countdown(r - now)), st(t::fg3())),
        ]),
        None => Line::styled("no reset time", st(t::fg3())),
    };
    f.render_widget(Paragraph::new(info), rows[2]);
}

fn pace_panel(f: &mut Frame, area: Rect, app: &App) {
    let inner = panel(f, area, "Pace", Some("this 5 h window".into()));
    let Some(p) = &app.pace else { return };
    let [chart, _, l1, l2, _, l3] =
        Layout::vertical([Min(2), Length(1), Length(1), Length(1), Length(1), Length(1)])
            .areas(inner);
    let mut pts: Vec<(f64, f64)> = p.bins.iter().enumerate().map(|(i, v)| (i as f64, *v)).collect();
    if pts.len() == 1 {
        pts.push((1.0, pts[0].1));
    }
    let maxy = pts.iter().map(|x| x.1).fold(1.0, f64::max);
    let ds = Dataset::default()
        .marker(Marker::Braille)
        .graph_type(GraphType::Line)
        .style(st(t::copper()))
        .data(&pts);
    let c = Chart::new(vec![ds])
        .style(Style::new().bg(t::surface()))
        .x_axis(Axis::default().bounds([0.0, (pts.len() - 1) as f64]))
        .y_axis(Axis::default().bounds([0.0, maxy * 1.1]));
    f.render_widget(c, chart);
    let w = inner.width;
    f.render_widget(Paragraph::new(kv("now", "tokens / min", tok(p.now_rate), w, st(t::fg()))), l1);
    f.render_widget(Paragraph::new(kv("window", "average", tok(p.avg_rate), w, st(t::fg()))), l2);

    let now = chrono::Utc::now().timestamp();
    let fh = app.limits.current.five_hour.as_ref();
    let reset = fh.and_then(|w| w.resets_at).map(|r| r as i64).filter(|&r| r > now);
    let pct = fh.and_then(|w| w.used_percentage).filter(|_| reset.is_some());
    let line = match (pct, reset) {
        (Some(pct), Some(reset)) if pct > 0.0 && p.total > 0 && p.now_rate > 0.0 => {
            let per_pct = p.total as f64 / pct;
            let mins = (100.0 - pct).max(0.0) * per_pct / p.now_rate;
            let hit = now + (mins * 60.0) as i64;
            if hit < reset {
                Line::styled(format!("▲ limit near {} at this pace", when(hit, now)), st(t::warn()))
            } else {
                Line::styled("below the limit at this pace", st(t::fg3()))
            }
        }
        (Some(_), Some(_)) => Line::styled("idle in the last 10 min", st(t::fg3())),
        _ => Line::styled("estimate needs the 5-hour limit", st(t::fg3())),
    };
    f.render_widget(Paragraph::new(line), l3);
}

fn today_panel(f: &mut Frame, area: Rect, s: &Stats) {
    let inner = panel(f, area, "Today", None);
    let w = inner.width;
    let v = st(t::fg());
    let mut lines = vec![
        kv("output", "", tk(s.today[OUT]), w, v),
        kv("input", "", tk(s.today[IN]), w, v),
        kv("cache read", "", tk(s.today[CR]), w, v),
        kv("cache write", "", tk(s.today[CW]), w, v),
        Line::default(),
        Line::styled(
            format!("{} messages · {} sessions", int(s.today_msgs), s.today_sessions),
            st(t::fg3()),
        ),
    ];
    if s.avg_out > 0.0 {
        let d = (s.today[OUT] as f64 / s.avg_out - 1.0) * 100.0;
        lines.push(Line::styled(
            format!("{}{:.0} % on the 30-day average", if d >= 0.0 { "+" } else { "−" }, d.abs()),
            st(t::fg3()),
        ));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn chart_panel(f: &mut Frame, area: Rect, s: &Stats) {
    let right = if s.peak.0 > 0 {
        Some(format!("peak {} · {}", tk(s.peak.0), s.peak.1.format("%-d %b")))
    } else {
        None
    };
    let inner = panel(f, area, "Output tokens per model", right);
    let [chart, _, legend] = Layout::vertical([Min(3), Length(1), Length(1)]).areas(inner);
    let pts: Vec<Vec<(f64, f64)>> = s
        .model_series
        .iter()
        .map(|(_, v)| v.iter().enumerate().map(|(i, y)| (i as f64, *y)).collect())
        .collect();
    let maxy = s.model_series.iter().flat_map(|(_, v)| v.iter().copied()).fold(1.0, f64::max);
    let ds: Vec<Dataset> = pts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            Dataset::default()
                .marker(Marker::Braille)
                .graph_type(GraphType::Line)
                .style(st(t::series(i)))
                .data(p)
        })
        .collect();
    let first = s.days.first().map(|d| d.date.format("%-d %b").to_string()).unwrap_or_default();
    let mid = s
        .days
        .get(s.days.len() / 2)
        .map(|d| d.date.format("%-d %b").to_string())
        .unwrap_or_default();
    let axis = st(t::fg3());
    let c = Chart::new(ds)
        .style(Style::new().bg(t::surface()))
        .x_axis(Axis::default().style(axis).bounds([0.0, (s.range - 1) as f64]).labels([
            Span::raw(first),
            Span::raw(mid),
            Span::raw("today"),
        ]))
        .y_axis(Axis::default().style(axis).bounds([0.0, maxy * 1.05]).labels([
            Span::raw("0"),
            Span::raw(tok(maxy / 2.0)),
            Span::raw(tok(maxy)),
        ]));
    f.render_widget(c, chart);
    let mut spans = Vec::new();
    for (i, sh) in s.model_share.iter().enumerate() {
        spans.push(Span::styled("■ ", st(t::series(i))));
        spans.push(Span::styled(format!("{} · {:.0} %    ", sh.name, sh.pct), st(t::fg2())));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), legend);
}

fn heat_panel(f: &mut Frame, area: Rect, s: &Stats) {
    let inner = panel(f, area, &format!("Activity · {HEAT_WEEKS} weeks"), None);
    let today = crate::stats::day_of(chrono::Utc::now().timestamp());
    let max = s.heat.iter().copied().max().unwrap_or(0).max(1);
    let cw = ((inner.width.saturating_sub(3)) / HEAT_WEEKS as u16).clamp(2, 3) as usize;
    let level = |v: u64| match v {
        0 => t::heat0(),
        v if (v as f64) < max as f64 / 3.0 => t::heat1(),
        v if (v as f64) < max as f64 * 2.0 / 3.0 => t::heat2(),
        _ => t::heat3(),
    };
    let mut lines = Vec::new();
    for (r, label) in ["M", "", "W", "", "F", "", "S"].iter().enumerate() {
        let mut spans = vec![Span::styled(format!("{label:<2} "), st(t::fg3()))];
        for c in 0..HEAT_WEEKS {
            let i = c * 7 + r;
            if s.heat_start + Duration::days(i as i64) > today {
                spans.push(Span::raw(" ".repeat(cw)));
            } else {
                spans.push(Span::styled("█".repeat(cw - 1), st(level(s.heat[i]))));
                spans.push(Span::raw(" "));
            }
        }
        lines.push(Line::from(spans));
    }
    lines.push(Line::default());
    let mut legend = vec![Span::styled("less ", st(t::fg3()))];
    for c in [t::heat0(), t::heat1(), t::heat2(), t::heat3()] {
        legend.push(Span::styled("■ ", st(c)));
    }
    legend.push(Span::styled(
        format!("more · streak {} day{}", s.streak, if s.streak == 1 { "" } else { "s" }),
        st(t::fg3()),
    ));
    lines.push(Line::from(legend));
    f.render_widget(Paragraph::new(lines), inner);
}

fn recent_panel(f: &mut Frame, area: Rect, s: &Stats) {
    let inner = panel(f, area, "Recent replies", None);
    let rows: Vec<Row> = s
        .recent
        .iter()
        .take(inner.height as usize)
        .map(|r| {
            let t0 = Local
                .timestamp_opt(r.ts, 0)
                .single()
                .map(|d| d.format("%H:%M:%S").to_string())
                .unwrap_or_default();
            Row::new(vec![
                Cell::from(Span::styled(t0, st(t::fg3()))),
                Cell::from(Span::styled(r.model.to_lowercase().replace(' ', "-"), st(t::fg2()))),
                Cell::from(Span::styled(r.project.clone(), st(t::fg()))),
                Cell::from(Span::styled(
                    format!("ctx {} · cache {:.0} %", tk(r.ctx), r.cache_pct),
                    st(t::fg3()),
                )),
                Cell::from(Line::styled(tk(r.out), st(t::fg())).right_aligned()),
            ])
        })
        .collect();
    let widths = [Length(8), Length(11), Length(16), Fill(1), Length(7)];
    f.render_widget(Table::new(rows, widths).column_spacing(2), inner);
}

fn projects_panel(f: &mut Frame, area: Rect, s: &Stats) {
    let inner = panel(f, area, "Projects", None);
    let name_w = 14usize;
    let bar_w = (inner.width as usize).saturating_sub(name_w + 7);
    let maxp = s.project_share.iter().map(|p| p.pct).fold(1.0, f64::max);
    let lines: Vec<Line> = s
        .project_share
        .iter()
        .map(|p| {
            let cells = p.pct / maxp * bar_w as f64;
            let full = cells.floor() as usize;
            let half = if cells - full as f64 >= 0.5 { "▌" } else { "" };
            let other = p.name == "other";
            let name: String = p.name.chars().take(name_w - 1).collect();
            pad_between(
                vec![
                    Span::styled(
                        format!("{name:<name_w$}"),
                        st(if other { t::fg3() } else { t::fg2() }),
                    ),
                    Span::styled(
                        format!("{}{half}", "█".repeat(full)),
                        st(if other { t::fg3() } else { t::copper() }),
                    ),
                ],
                vec![Span::styled(format!("{:.0} %", p.pct), st(t::fg()))],
                inner.width,
            )
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

// ---------- tables ----------

fn table<'a>(header: &[&'a str], rows: Vec<Row<'a>>, widths: Vec<Constraint>) -> Table<'a> {
    let head = Row::new(header.iter().enumerate().map(|(i, h)| {
        let l = Line::from(*h);
        Cell::from(if i == 0 { l } else { l.right_aligned() })
    }))
    .style(Style::new().bg(t::wood()).fg(t::fg()));
    Table::new(rows, widths)
        .header(head)
        .column_spacing(2)
        .row_highlight_style(Style::new().bg(t::line()).fg(t::fg()))
}

fn num(s: String) -> Cell<'static> {
    Cell::from(Line::from(s).right_aligned())
}

fn days(f: &mut Frame, area: Rect, app: &mut App, s: &Stats) {
    let inner = panel(
        f,
        area,
        &format!("Days · {} days", s.range),
        Some(format!("{} messages", int(s.total_msgs as u64))),
    );
    let rows: Vec<Row> = s
        .days
        .iter()
        .rev()
        .map(|d| {
            let style = if d.msgs == 0 { st(t::fg3()) } else { st(t::fg2()) };
            Row::new(vec![
                Cell::from(d.date.format("%a %-d %b").to_string()),
                num(tk(d.tok[OUT])),
                num(tk(d.tok[IN])),
                num(tk(d.tok[CR])),
                num(tk(d.tok[CW])),
                num(int(d.msgs)),
                num(d.sessions.to_string()),
            ])
            .style(style)
        })
        .collect();
    let widths = vec![Length(14), Fill(1), Fill(1), Fill(1), Fill(1), Fill(1), Fill(1)];
    let tb = table(
        &["DATE", "OUTPUT", "INPUT", "CACHE READ", "CACHE WRITE", "MESSAGES", "SESSIONS"],
        rows,
        widths,
    );
    f.render_stateful_widget(tb, inner, &mut app.tables[0]);
}

/// kind 1 = projects, 2 = sessions.
fn rows_view(f: &mut Frame, area: Rect, app: &mut App, s: &Stats, kind: usize) {
    let now = chrono::Utc::now().timestamp();
    let src: &[StatRow] = if kind == 1 { &s.projects } else { &s.sessions };
    let title = if kind == 1 { "Projects" } else { "Sessions" };
    let inner = panel(
        f,
        area,
        &format!("{title} · {} days", RANGES[app.range_ix]),
        Some(format!("{} {}", src.len(), title.to_lowercase())),
    );
    let rows: Vec<Row> = src
        .iter()
        .map(|r| {
            let mut cells = vec![];
            if kind == 2 {
                cells.push(Cell::from(when(r.last, now)));
            }
            cells.push(Cell::from(Span::styled(r.name.clone(), st(t::fg()))));
            if kind == 2 {
                cells.push(Cell::from(r.model.clone()));
            }
            cells.extend([
                num(tk(r.tok[OUT])),
                num(tk(r.tok[IN])),
                num(tk(r.tok[CR])),
                num(tk(r.tok[CW])),
                num(int(r.msgs)),
            ]);
            if kind == 1 {
                cells.push(num(r.sessions.to_string()));
                cells.push(num(when(r.last, now)));
            }
            Row::new(cells).style(st(t::fg2()))
        })
        .collect();
    let (header, widths): (Vec<&str>, Vec<Constraint>) = if kind == 1 {
        (
            vec![
                "PROJECT",
                "OUTPUT",
                "INPUT",
                "CACHE READ",
                "CACHE WRITE",
                "MESSAGES",
                "SESSIONS",
                "LAST ACTIVE",
            ],
            vec![Fill(2), Fill(1), Fill(1), Fill(1), Fill(1), Fill(1), Fill(1), Length(14)],
        )
    } else {
        (
            vec![
                "LAST ACTIVE",
                "PROJECT",
                "MODEL",
                "OUTPUT",
                "INPUT",
                "CACHE READ",
                "CACHE WRITE",
                "MESSAGES",
            ],
            vec![Length(14), Fill(2), Length(12), Fill(1), Fill(1), Fill(1), Fill(1), Fill(1)],
        )
    };
    let mut tb = table(&header, rows, widths);
    if kind == 2 {
        // First column is not the name here, so align the header like the cells: only numbers right.
        let head = Row::new(header.iter().enumerate().map(|(i, h)| {
            let l = Line::from(*h);
            Cell::from(if i < 3 { l } else { l.right_aligned() })
        }))
        .style(Style::new().bg(t::wood()).fg(t::fg()));
        tb = tb.header(head);
    }
    f.render_stateful_widget(tb, inner, &mut app.tables[kind]);
}

// ---------- usage ----------

fn usd(x: f64) -> String {
    if x < 10.0 { format!("${x:.2}") } else { format!("${}", int(x.round() as u64)) }
}

fn per_mtok(x: f64) -> String {
    let s = format!("{x:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.contains('.') && s.len() - s.find('.').unwrap() == 2 {
        format!("${s}0")
    } else {
        format!("${s}")
    }
}

fn usage_view(f: &mut Frame, area: Rect, app: &App, s: &Stats) {
    let u = &s.usage;
    let model_rows = (u.models.len() * 2 + 3).min(15) as u16;
    let [r1, r2, r3] =
        Layout::vertical([Length(9), Length(model_rows + 1), Min(6)]).spacing(1).areas(area);
    let [a, b, c] = Layout::horizontal([Fill(1), Fill(1), Fill(1)]).spacing(2).areas(r1);

    // API equivalent
    let inner =
        panel(f, a, &format!("API equivalent · {} days", app.range()), Some("list prices".into()));
    let [big, _, rest] = Layout::vertical([Length(4), Length(1), Min(0)]).areas(inner);
    let bt = BigText::builder()
        .pixel_size(PixelSize::Quadrant)
        .style(st(t::copper()))
        .lines(vec![usd(u.total).into()])
        .build();
    f.render_widget(bt, big);
    let mut lines = vec![
        Line::from(vec![
            Span::styled("average ", st(t::fg3())),
            Span::styled(usd(u.total / app.range() as f64), st(t::fg())),
            Span::styled(" a day", st(t::fg3())),
        ]),
        Line::from(vec![
            Span::styled("all time ", st(t::fg3())),
            Span::styled(usd(u.all_time), st(t::fg())),
            Span::styled(if u.all_time_estimated { " (estimate)" } else { "" }, st(t::fg3())),
        ]),
    ];
    if u.unpriced_msgs > 0 {
        lines.push(Line::styled(
            format!("{} replies on models with no price, left out", int(u.unpriced_msgs)),
            st(t::warn()),
        ));
    } else if u.fast_msgs > 0 {
        lines.push(Line::styled(
            format!("{} replies in fast mode (2 ×)", int(u.fast_msgs)),
            st(t::fg3()),
        ));
    }
    f.render_widget(Paragraph::new(lines), rest);

    // Cache
    let inner = panel(f, b, "Cache", None);
    let [big, _, rest] = Layout::vertical([Length(4), Length(1), Min(0)]).areas(inner);
    let bt = BigText::builder()
        .pixel_size(PixelSize::Quadrant)
        .style(st(t::fg()))
        .lines(vec![format!("{:.1}%", u.hit_pct).into()])
        .build();
    f.render_widget(bt, big);
    f.render_widget(
        Paragraph::new(vec![
            Line::styled("of prompt tokens came from the cache", st(t::fg3())),
            Line::from(vec![
                Span::styled("saved ", st(t::fg3())),
                Span::styled(usd(u.saving), st(t::fg())),
                Span::styled(" against no cache", st(t::fg3())),
            ]),
        ]),
        rest,
    );

    // Where the money goes
    let inner = panel(f, c, "Where the money goes", None);
    let mut parts = [
        ("cache read", u.parts[2], t::series(0)),
        ("cache write", u.parts[3], t::series(1)),
        ("output", u.parts[1], t::copper()),
        ("input", u.parts[0], t::series(2)),
    ];
    parts.sort_by(|a, b| b.1.total_cmp(&a.1));
    let w = inner.width as usize;
    let mut cells: Vec<usize> = parts
        .iter()
        .map(|p| {
            if p.1 <= 0.0 || u.total <= 0.0 {
                0
            } else {
                ((p.1 / u.total * w as f64).round() as usize).max(1)
            }
        })
        .collect();
    let used: usize = cells.iter().sum();
    if used != w && cells[0] > 0 {
        cells[0] = (cells[0] + w).saturating_sub(used);
    }
    let mut lines = vec![Line::from(
        parts
            .iter()
            .zip(&cells)
            .map(|(p, &n)| Span::styled("█".repeat(n), st(p.2)))
            .collect::<Vec<_>>(),
    )];
    lines.push(Line::default());
    for p in &parts {
        let pct = if u.total > 0.0 { p.1 * 100.0 / u.total } else { 0.0 };
        lines.push(pad_between(
            vec![Span::styled("■ ", st(p.2)), Span::styled(p.0.to_string(), st(t::fg2()))],
            vec![
                Span::styled(usd(p.1), st(t::fg())),
                Span::styled(format!("  {pct:>3.0} %"), st(t::fg3())),
            ],
            inner.width,
        ));
    }
    f.render_widget(Paragraph::new(lines), inner);

    // Per model
    let inner = panel(f, r2, "Per model", Some("price per million tokens under each model".into()));
    let mut rows = Vec::new();
    let mut tot = ([0u64; 4], 0u64, 0u64, 0.0f64);
    for m in &u.models {
        let w5 = m.tok[CW].saturating_sub(m.cw1h);
        rows.push(
            Row::new(vec![
                Cell::from(Span::styled(m.name.clone(), st(t::fg()))),
                num(tk(m.tok[IN])),
                num(tk(m.tok[OUT])),
                num(tk(m.tok[CR])),
                num(tk(w5)),
                num(tk(m.cw1h)),
                num(int(m.msgs)),
                Cell::from(
                    Line::styled(
                        if m.price.is_some() { usd(m.cost) } else { "no price".into() },
                        st(if m.price.is_some() { t::copper() } else { t::warn() }),
                    )
                    .right_aligned(),
                ),
            ])
            .style(st(t::fg2())),
        );
        if let Some(p) = m.price {
            rows.push(price_row(&p));
        }
        for i in 0..4 {
            tot.0[i] += m.tok[i];
        }
        tot.1 += m.cw1h;
        tot.2 += m.msgs;
        tot.3 += m.cost;
    }
    rows.push(
        Row::new(vec![
            Cell::from("Total"),
            num(tk(tot.0[IN])),
            num(tk(tot.0[OUT])),
            num(tk(tot.0[CR])),
            num(tk(tot.0[CW].saturating_sub(tot.1))),
            num(tk(tot.1)),
            num(int(tot.2)),
            Cell::from(Line::styled(usd(tot.3), st(t::copper())).right_aligned()),
        ])
        .style(st(t::fg())),
    );
    let widths = vec![Fill(2), Fill(1), Fill(1), Fill(1), Fill(1), Fill(1), Fill(1), Fill(1)];
    let tb = table(
        &[
            "MODEL",
            "INPUT",
            "OUTPUT",
            "CACHE READ",
            "WRITE 5 M",
            "WRITE 1 H",
            "MESSAGES",
            "API COST",
        ],
        rows,
        widths,
    );
    f.render_widget(tb, inner);

    // Per day and per project
    let [l, r] = Layout::horizontal([Fill(17), Fill(10)]).spacing(2).areas(r3);
    let peak = u.per_day.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
    let right = peak.filter(|p| p.1 > 0.0).and_then(|(i, v)| {
        s.days.get(i).map(|d| format!("peak {} · {}", usd(v), d.date.format("%-d %b")))
    });
    let inner = panel(f, l, "API equivalent per day", right);
    let [chart, axis] = Layout::vertical([Min(1), Length(1)]).areas(inner);
    // One value per column, so the bars fill the panel at any range.
    let n = u.per_day.len().max(1);
    let wcol = chart.width.max(1) as usize;
    let data: Vec<u64> =
        (0..wcol).map(|c| (u.per_day[(c * n / wcol).min(n - 1)] * 100.0) as u64).collect();
    f.render_widget(
        Sparkline::default().data(&data).style(Style::new().fg(t::copper()).bg(t::surface())),
        chart,
    );
    let first = s.days.first().map(|d| d.date.format("%-d %b").to_string()).unwrap_or_default();
    let mid = s
        .days
        .get(s.days.len() / 2)
        .map(|d| d.date.format("%-d %b").to_string())
        .unwrap_or_default();
    let half = (axis.width as usize / 2).saturating_sub(first.len() + mid.len() / 2);
    f.render_widget(
        Paragraph::new(pad_between(
            vec![
                Span::styled(first, st(t::fg3())),
                Span::raw(" ".repeat(half)),
                Span::styled(mid, st(t::fg3())),
            ],
            vec![Span::styled("today", st(t::fg3()))],
            axis.width,
        )),
        axis,
    );

    let inner = panel(f, r, "Per project", Some(format!("prices {PRICES_DATE}")));
    let lines: Vec<Line> = u
        .projects
        .iter()
        .map(|(name, c)| {
            let other = name == "other";
            pad_between(
                vec![Span::styled(name.clone(), st(if other { t::fg3() } else { t::fg2() }))],
                vec![Span::styled(usd(*c), st(if other { t::fg3() } else { t::fg() }))],
                inner.width,
            )
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

fn price_row(p: &Price) -> Row<'static> {
    let c = |x: f64| Cell::from(Line::styled(per_mtok(x), st(t::fg3())).right_aligned());
    Row::new(vec![
        Cell::from(""),
        c(p.input),
        c(p.output),
        c(p.read),
        c(p.write_5m),
        c(p.write_1h),
        Cell::from(""),
        Cell::from(""),
    ])
}
