//! Colours from the nordbye.it brand ("The Study"), dark half.
//! Green is a lit point: use `lit()` once per view, never as a fill or a border.

use ratatui::style::Color;
use std::sync::OnceLock;

static TRUECOLOR: OnceLock<bool> = OnceLock::new();

pub fn force_truecolor() {
    let _ = TRUECOLOR.set(true);
}

fn truecolor() -> bool {
    *TRUECOLOR.get_or_init(|| {
        let env = |k: &str| std::env::var(k).unwrap_or_default().to_lowercase();
        let ct = env("COLORTERM");
        let tp = env("TERM_PROGRAM");
        let term = env("TERM");
        ct.contains("truecolor")
            || ct.contains("24bit")
            || ["iterm.app", "wezterm", "ghostty", "vscode", "apple_terminal_truecolor"]
                .contains(&tp.as_str())
            || term.contains("kitty")
            || term.contains("ghostty")
            || term.contains("direct")
    })
}

fn rgb(hex: u32) -> Color {
    let (r, g, b) = ((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    if truecolor() { Color::Rgb(r, g, b) } else { Color::Indexed(nearest_256(r, g, b)) }
}

fn nearest_256(r: u8, g: u8, b: u8) -> u8 {
    const LV: [i32; 6] = [0, 95, 135, 175, 215, 255];
    let near = |v: u8| (0..6).min_by_key(|&i| (LV[i] - v as i32).abs()).unwrap();
    let (ri, gi, bi) = (near(r), near(g), near(b));
    let dist = |a: (i32, i32, i32)| {
        (a.0 - r as i32).pow(2) + (a.1 - g as i32).pow(2) + (a.2 - b as i32).pow(2)
    };
    let cube = (LV[ri], LV[gi], LV[bi]);
    let avg = (r as i32 + g as i32 + b as i32) / 3;
    let gi_ = ((avg - 8).max(0) / 10).min(23);
    let gv = 8 + 10 * gi_;
    if dist((gv, gv, gv)) < dist(cube) {
        (232 + gi_) as u8
    } else {
        (16 + 36 * ri + 6 * gi + bi) as u8
    }
}

macro_rules! tokens {
    ($($name:ident = $hex:expr;)*) => { $(pub fn $name() -> Color { rgb($hex) })* };
}

tokens! {
    bg = 0x090c0a;       // bg-2, the screen
    surface = 0x191f1a;  // raised panel
    line = 0x2a382c;     // hairline, empty gauge, selected row
    fg = 0xe9ebe9;       // snow
    fg2 = 0xa1ada3;      // snow-2
    fg3 = 0x778a7a;      // snow-3, labels
    wood = 0x4a3520;     // table headers (fg only on it, never fg3)
    brass = 0x7f5a2f;    // rules
    copper = 0xc09955;   // labels on rules, bars
    lit = 0x65a16e;      // the one green point
    warn = 0xd8b477;
    danger = 0xd18e83;
    heat0 = 0x1c251d;
    heat1 = 0x2c4630;
    heat2 = 0x44704b;
    heat3 = 0x5f9c68;
}

/// Data series, fixed order, never cycled (brand.ts `dataSeries`, dark values).
pub fn series(i: usize) -> Color {
    rgb([0x5f9c68, 0xc26191, 0x3f8fd0, 0xc9713f, 0x7463c7][i.min(4)])
}

/// Limit state colour: snow-2 below 50 %, warn from 50 %, danger from 80 %.
pub fn level(pct: f64) -> Color {
    if pct >= 80.0 {
        danger()
    } else if pct >= 50.0 {
        warn()
    } else {
        fg2()
    }
}
