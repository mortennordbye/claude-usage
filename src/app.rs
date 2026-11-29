use crate::data::{Data, Progress, Scanner};
use crate::limits::{self, Limits};
use crate::stats::{self, Pace, Stats};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub const RANGES: [usize; 3] = [7, 30, 90];
pub const VIEWS: [&str; 5] = ["Overview", "Days", "Projects", "Sessions", "Usage"];

pub struct App {
    pub view: usize,
    pub range_ix: usize,
    pub data: Option<Arc<Data>>,
    pub stats: Option<Rc<Stats>>,
    pub pace: Option<Rc<Pace>>,
    pub limits: Limits,
    pub tables: [TableState; 4],
    pub progress: Arc<Progress>,
    rx: Option<Receiver<Arc<Data>>>,
    last_refresh: Option<Instant>,
    /// Set by `--snapshot --demo`: keep the limits given, never read the real ones.
    pub fixed_limits: bool,
    stats_dirty: bool,
}

impl App {
    pub fn new(scanner: Option<Scanner>, data: Option<Data>) -> App {
        let (rx, progress) = match scanner {
            Some(s) => (Some(s.rx), s.progress),
            None => (None, Arc::new(Progress::default())),
        };
        App {
            view: 0,
            range_ix: 1,
            data: data.map(Arc::new),
            stats: None,
            pace: None,
            limits: Limits::default(),
            tables: Default::default(),
            progress,
            rx,
            last_refresh: None,
            fixed_limits: false,
            stats_dirty: true,
        }
    }

    pub fn range(&self) -> usize {
        RANGES[self.range_ix]
    }

    /// Takes new data, reloads limits every 2 s, recomputes what changed.
    pub fn tick(&mut self) {
        if let Some(rx) = &self.rx {
            while let Ok(d) = rx.try_recv() {
                self.data = Some(d);
                self.stats_dirty = true;
            }
        }
        let due = self.last_refresh.is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        if due {
            if !self.fixed_limits {
                self.limits = limits::load();
            }
            self.last_refresh = Some(Instant::now());
            // Clock-dependent numbers (today, active sessions) move even without new data.
            self.stats_dirty |= self.stats.is_some();
        }
        let Some(d) = &self.data else { return };
        let now = chrono::Utc::now().timestamp();
        if self.stats_dirty {
            self.stats = Some(Rc::new(stats::compute(d, now, self.range())));
            self.stats_dirty = false;
        }
        if due || self.pace.is_none() {
            let start = self
                .limits
                .current
                .five_hour
                .as_ref()
                .and_then(|w| w.resets_at)
                .map(|r| r as i64 - 5 * 3600);
            self.pace = Some(Rc::new(stats::pace(d, now, start)));
        }
    }

    /// Returns true to quit.
    pub fn key(&mut self, k: KeyEvent) -> bool {
        let table = self.view.checked_sub(1).map(|i| &mut self.tables[i]);
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => return true,
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => return true,
            KeyCode::Tab => self.view = (self.view + 1) % VIEWS.len(),
            KeyCode::BackTab => self.view = (self.view + VIEWS.len() - 1) % VIEWS.len(),
            KeyCode::Char(c @ '1'..='5') => self.view = c as usize - '1' as usize,
            KeyCode::Left | KeyCode::Char('h') if self.range_ix > 0 => {
                self.range_ix -= 1;
                self.stats_dirty = true;
            }
            KeyCode::Right | KeyCode::Char('l') if self.range_ix + 1 < RANGES.len() => {
                self.range_ix += 1;
                self.stats_dirty = true;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(t) = table {
                    t.select_next()
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(t) = table {
                    t.select_previous()
                }
            }
            KeyCode::PageDown => {
                if let Some(t) = table {
                    t.scroll_down_by(20)
                }
            }
            KeyCode::PageUp => {
                if let Some(t) = table {
                    t.scroll_up_by(20)
                }
            }
            KeyCode::Char('r') => self.progress.full_rescan.store(true, Ordering::Relaxed),
            _ => {}
        }
        false
    }
}
