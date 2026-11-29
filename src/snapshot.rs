//! `claude-usage --snapshot out.html [--view 1-5] [--size 140x42]`: renders one frame to HTML.
//! Used to compare the real result with the planned picture.

use crate::app::App;
use crate::data::{Data, Msg, Scanner};
use crate::limits::{Account, Limits, Window};
use crate::{theme, ui};
use anyhow::{Context, Result};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::{Color, Modifier};

fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}

fn hex(c: Color, default: &str) -> String {
    match c {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        _ => default.to_string(),
    }
}

pub fn run(args: &[String]) -> Result<()> {
    theme::force_truecolor();
    let out = arg(args, "--snapshot").context("--snapshot needs a file name")?;
    let view: usize = arg(args, "--view").and_then(|v| v.parse().ok()).unwrap_or(1);
    let (w, h) = arg(args, "--size")
        .and_then(|s| s.split_once('x'))
        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        .unwrap_or((140u16, 42u16));

    let demo = args.iter().any(|a| a == "--demo");
    let data = if demo { demo_data() } else { Scanner::once() };
    let mut app = App::new(None, Some(data));
    if demo {
        app.limits = demo_limits();
        app.fixed_limits = true;
    }
    app.view = view.clamp(1, 5) - 1;
    app.tick();
    let mut term = Terminal::new(TestBackend::new(w, h))?;
    term.draw(|f| ui::draw(f, &mut app))?;

    let (fg0, bg0) = ("#e9ebe9", "#090c0a");
    let buf = term.backend().buffer();
    let mut html = format!(
        "<!doctype html><meta charset=utf-8><body style=\"margin:0;background:{bg0}\"><style>div{{display:flex;height:36px}}i{{font-style:normal;display:inline-block;width:16.8px;height:36px;line-height:36px;text-align:center;overflow:visible;white-space:pre}}</style><div id=\"frame\" style=\"padding:24px;font:26px Menlo,monospace;color:{fg0};background:{bg0};display:inline-block;height:auto\">"
    );
    for y in 0..h {
        html.push_str("<div>");
        let mut x = 0;
        while x < w {
            let c = &buf[(x, y)];
            let mut style = format!("color:{};background:{}", hex(c.fg, fg0), hex(c.bg, bg0));
            if c.modifier.contains(Modifier::UNDERLINED) {
                style.push_str(";text-decoration:underline;text-decoration-color:#7f5a2f;text-underline-offset:6px");
            }
            let sym = c.symbol().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            html.push_str(&format!("<i style=\"{style}\">{sym}</i>"));
            x += 1;
        }
        html.push_str("</div>");
    }
    html.push_str("</div></body>");
    std::fs::write(out, html)?;
    println!("{out}");
    Ok(())
}

/// Made-up usage for screenshots, so no real account, project or number is shown.
fn demo_data() -> Data {
    let mut seed: u64 = 0x5eed;
    let mut rnd = move |lo: u64, hi: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        lo + (seed >> 33) % (hi - lo + 1)
    };
    let models = ["Opus 5.5", "Sonnet 5.5", "Haiku 5.5", "Fable 5.2"];
    let projects = ["api-server", "website", "infra", "dotfiles", "mobile-app", "notes", "scratch"];
    let now = chrono::Utc::now().timestamp();
    let mut msgs = Vec::new();
    let mut session = 0u32;
    for day in (0..120i64).rev() {
        if rnd(0, 9) < 2 && day > 0 {
            continue;
        }
        for _ in 0..rnd(2, 6) {
            session += 1;
            let count = rnd(40, 320) as i64;
            let step = rnd(10, 40) as i64;
            // Today's sessions end at various times up to now; older days anywhere in the day.
            let end = now
                - day * 86_400
                - if day == 0 { rnd(5, 4 * 3600) as i64 } else { rnd(0, 40_000) as i64 };
            let project = (rnd(0, 99) % projects.len() as u64).min(rnd(0, 6)) as u16;
            for i in 0..count {
                let ts = end - (count - i) * step;
                let model = match rnd(0, 99) {
                    0..=79 => 0,
                    80..=91 => 1,
                    92..=97 => 2,
                    _ => 3,
                };
                msgs.push(Msg {
                    ts,
                    model,
                    project,
                    session,
                    tok: [rnd(2, 60), rnd(80, 3_000), rnd(40_000, 220_000), rnd(500, 12_000)],
                    cw1h: 0,
                    flags: 0,
                });
                let last = msgs.last_mut().unwrap();
                last.cw1h = last.tok[3] * 9 / 10;
            }
        }
    }
    msgs.sort_by_key(|m| m.ts);
    Data {
        msgs,
        models: models.iter().map(|s| s.to_string()).collect(),
        projects: projects.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

fn demo_limits() -> Limits {
    let now = chrono::Utc::now().timestamp() as f64;
    let w = |p: f64, r: f64| Some(Window { used_percentage: Some(p), resets_at: Some(now + r) });
    Limits {
        current: Account {
            email: "you@example.com".into(),
            saved_at: Some(now - 40.0),
            five_hour: w(42.0, 2.0 * 3600.0 + 1_680.0),
            seven_day: w(63.0, 3.0 * 86_400.0 + 50_400.0),
            ..Default::default()
        },
        others: vec![Account {
            email: "work@example.com".into(),
            five_hour: w(2.0, 3_600.0),
            seven_day: w(18.0, 5.0 * 86_400.0),
            ..Default::default()
        }],
    }
}
