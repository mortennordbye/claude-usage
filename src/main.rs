mod app;
mod data;
mod limits;
mod pricing;
mod snapshot;
mod stats;
mod theme;
mod ui;

use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use std::time::Duration;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--snapshot") {
        return snapshot::run(&args);
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "claude-usage: Claude Code usage on this laptop.\n\nKeys: q quit, tab view, 1-5 jump, left/right range, up/down scroll, r rescan."
        );
        return Ok(());
    }
    let mut terminal = ratatui::init();
    let res = run(&mut terminal);
    ratatui::restore();
    res
}

fn run(terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
    let mut app = app::App::new(Some(data::Scanner::spawn()), None);
    loop {
        app.tick();
        terminal.draw(|f| ui::draw(f, &mut app))?;
        if event::poll(Duration::from_millis(250))?
            && let Event::Key(k) = event::read()?
            && k.kind == KeyEventKind::Press
            && app.key(k)
        {
            return Ok(());
        }
    }
}
