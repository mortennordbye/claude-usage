//! Plan limits as ~/.claude/statusline.sh saves them, one entry per account.

use crate::data::{claude_home, home};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Clone, Default)]
pub struct Window {
    pub used_percentage: Option<f64>,
    pub resets_at: Option<f64>,
}

#[derive(Deserialize, Clone, Default)]
pub struct Account {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    pub saved_at: Option<f64>,
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
}

impl Account {
    pub fn label(&self) -> &str {
        if !self.email.is_empty() {
            &self.email
        } else if !self.name.is_empty() {
            &self.name
        } else {
            "unknown account"
        }
    }
}

#[derive(Deserialize, Default)]
struct File {
    current: Option<String>,
    #[serde(default)]
    accounts: HashMap<String, Account>,
}

#[derive(Deserialize)]
struct ClaudeJson {
    #[serde(rename = "oauthAccount")]
    oauth: Option<OAuth>,
}

#[derive(Deserialize)]
struct OAuth {
    #[serde(rename = "accountUuid", default)]
    id: String,
    #[serde(rename = "emailAddress", default)]
    email: String,
    #[serde(rename = "displayName", default)]
    name: String,
}

#[derive(Default, Clone)]
pub struct Limits {
    /// The account signed in now. Its limits may be missing until the status line runs.
    pub current: Account,
    pub others: Vec<Account>,
}

pub fn load() -> Limits {
    let file: File = std::fs::read(claude_home().join("state").join("usage-limits.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    // ~/.claude.json knows a switch before the status line runs again.
    let signed_in = std::fs::read(home().join(".claude.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<ClaudeJson>(&b).ok())
        .and_then(|c| c.oauth);
    let current_id =
        signed_in.as_ref().map(|o| o.id.clone()).or(file.current.clone()).unwrap_or_default();
    let mut current = file.accounts.get(&current_id).cloned().unwrap_or_default();
    if let Some(o) = signed_in {
        current.id = o.id;
        current.email = o.email;
        current.name = o.name;
    }
    let mut others: Vec<Account> =
        file.accounts.into_values().filter(|a| a.id != current_id).collect();
    others.sort_by(|a, b| a.label().cmp(b.label()));
    Limits { current, others }
}
