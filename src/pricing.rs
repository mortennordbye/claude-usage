//! Claude API list prices, to show what the logged use would cost on the API.
//! Source: platform.claude.com/docs/en/about-claude/pricing, read 2026-11-29.
//! A model missing here has no price and is left out of every total, never guessed.

use crate::data::{CR, CW, FAST, IN, Msg, OUT, US_ONLY};

pub const PRICES_DATE: &str = "2026-11-29";

/// USD per million tokens.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub read: f64,
    pub write_5m: f64,
    pub write_1h: f64,
    /// Fast mode exists for this model and costs 2x every token kind.
    pub fast: bool,
    /// Haiku 5.5: a prompt above 100k tokens costs 5x every token kind.
    pub long_prompt_tier: bool,
}

const fn p(input: f64, output: f64, read: f64, fast: bool) -> Price {
    Price {
        input,
        output,
        read,
        write_5m: input * 1.25,
        write_1h: input * 2.0,
        fast,
        long_prompt_tier: false,
    }
}

/// Looks up a model by its display name (`data::model_name`), e.g. "Opus 5.5".
pub fn price(model: &str) -> Option<Price> {
    Some(match model {
        "Fable 5.2" | "Mythos 5.2" => p(8.0, 40.0, 0.20, true),
        "Fable 5.1" | "Mythos 5.1" => p(10.0, 50.0, 0.25, false),
        "Fable 5" | "Mythos 5" => p(10.0, 50.0, 1.0, false),
        "Opus 5.5" => p(4.0, 20.0, 0.20, true),
        "Opus 5" | "Opus 4.8" => p(5.0, 25.0, 0.50, true),
        "Opus 4.7" | "Opus 4.6" | "Opus 4.5" => p(5.0, 25.0, 0.50, false),
        "Opus 4.1" | "Opus 4" => p(15.0, 75.0, 1.50, false),
        "Sonnet 5.5" => p(2.0, 10.0, 0.10, false),
        "Sonnet 5" => p(2.0, 10.0, 0.20, false),
        "Sonnet 4.6" | "Sonnet 4.5" | "Sonnet 4" => p(3.0, 15.0, 0.30, false),
        "Haiku 5.5" => Price { long_prompt_tier: true, ..p(0.10, 0.50, 0.01, false) },
        "Haiku 4.5" => p(1.0, 5.0, 0.10, false),
        _ => return None,
    })
}

/// Cost split by token kind: [input, output, cache read, cache write].
pub fn cost_parts(m: &Msg, pr: &Price) -> [f64; 4] {
    let write_5m = m.tok[CW].saturating_sub(m.cw1h);
    let mut f = 1.0;
    if pr.long_prompt_tier && m.tok[IN] + m.tok[CR] + m.tok[CW] > 100_000 {
        f *= 5.0;
    }
    if pr.fast && m.flags & FAST != 0 {
        f *= 2.0;
    }
    if m.flags & US_ONLY != 0 {
        f *= 1.1;
    }
    let mt = |n: u64, per: f64| n as f64 * per / 1e6 * f;
    [
        mt(m.tok[IN], pr.input),
        mt(m.tok[OUT], pr.output),
        mt(m.tok[CR], pr.read),
        mt(write_5m, pr.write_5m) + mt(m.cw1h, pr.write_1h),
    ]
}

/// What the cache reads would have cost as plain input, minus what they cost.
pub fn cache_saving(m: &Msg, pr: &Price) -> f64 {
    m.tok[CR] as f64 * (pr.input - pr.read) / 1e6
}

/// Totals from stats-cache.json have no TTL split: priced as 1-hour writes.
pub fn history_cost(tok: &[u64; 4], pr: &Price) -> f64 {
    (tok[IN] as f64 * pr.input
        + tok[OUT] as f64 * pr.output
        + tok[CR] as f64 * pr.read
        + tok[CW] as f64 * pr.write_1h)
        / 1e6
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(tok: [u64; 4], cw1h: u64, flags: u8) -> Msg {
        Msg { ts: 0, model: 0, project: 0, session: 0, tok, cw1h, flags }
    }

    #[test]
    fn opus_reply_by_hand() {
        // 2 in, 474 out, 25 473 read, 18 373 written for 1 hour, at $4 / $20 / $0.20 / $8.
        let c = cost_parts(&msg([2, 474, 25_473, 18_373], 18_373, 0), &price("Opus 5.5").unwrap());
        let want = [2.0 * 4.0, 474.0 * 20.0, 25_473.0 * 0.20, 18_373.0 * 8.0].map(|x| x / 1e6);
        for (a, b) in c.iter().zip(want) {
            assert!((a - b).abs() < 1e-12, "{a} != {b}");
        }
    }

    #[test]
    fn write_ttl_split() {
        let c = cost_parts(&msg([0, 0, 0, 1_000_000], 400_000, 0), &price("Sonnet 5.5").unwrap());
        assert!((c[3] - (0.6 * 2.5 + 0.4 * 4.0)).abs() < 1e-9);
    }

    #[test]
    fn modifiers() {
        let opus = price("Opus 5.5").unwrap();
        let base = cost_parts(&msg([0, 1_000_000, 0, 0], 0, 0), &opus)[1];
        assert_eq!(base, 20.0);
        assert_eq!(cost_parts(&msg([0, 1_000_000, 0, 0], 0, FAST), &opus)[1], 40.0);
        assert!((cost_parts(&msg([0, 1_000_000, 0, 0], 0, US_ONLY), &opus)[1] - 22.0).abs() < 1e-9);
        // Fast has no price on Fable 5.1: the flag changes nothing.
        assert_eq!(
            cost_parts(&msg([0, 1_000_000, 0, 0], 0, FAST), &price("Fable 5.1").unwrap())[1],
            50.0
        );
        // Haiku 5.5 long prompt: 5x, including the output.
        let h = price("Haiku 5.5").unwrap();
        assert_eq!(cost_parts(&msg([100_000, 1_000_000, 0, 0], 0, 0), &h)[1], 0.5);
        assert_eq!(cost_parts(&msg([100_001, 1_000_000, 0, 0], 0, 0), &h)[1], 2.5);
    }

    #[test]
    fn page_values() {
        let f = price("Fable 5.2").unwrap();
        assert_eq!((f.write_5m, f.write_1h), (10.0, 16.0));
        let h = price("Haiku 5.5").unwrap();
        assert_eq!((h.write_5m, h.write_1h), (0.125, 0.2));
        assert_eq!(price("Gpt 5"), None);
    }
}
