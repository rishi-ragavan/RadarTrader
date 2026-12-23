//! Compares the radar with contracts that pay on the real foot traffic of the same five chains.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::{Datelike, NaiveDate, Utc};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::AppResult;
use crate::http;
use crate::index::{changes, estimates};
use crate::looks::{Kind, Looks, CHAINS};
use crate::refresh::{app_db, now};

const SERIES: [&str; 5] = ["KXCOSTFT", "KXHDFT", "KXLOWFT", "KXTGTFT", "KXWMTFT"];
/// Decibels per 1% of traffic: the plausible range, and its middle.
const SLOPE: [f64; 3] = [0.012, 0.020, 0.028];
/// A forecast is only made once most of the month has been seen.
const FREEZE_FROM_DAY: u32 = 25;

/// Percentage points against the average of the five chains.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Points {
    pub mid: f64,
    pub low: f64,
    pub high: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RadarMonth {
    pub chain: String,
    pub month: i32,
    pub points: Points,
}

/// Year-on-year change of each chain in the latest months, from the radar alone.
pub fn radar_months(looks: &Looks, latest: usize) -> Vec<RadarMonth> {
    let month = |d: NaiveDate| d.year() * 12 + d.month0() as i32;
    let index = estimates(&changes(looks, Kind::Lot, 12, |r| month(r.day)));
    let mut months: Vec<i32> = index.keys().map(|k| k.1).collect();
    months.sort_unstable();
    months.dedup();
    let from = months.len().saturating_sub(latest);
    index
        .iter()
        .filter(|((_, m), _)| months[from..].contains(m))
        .map(|(&(chain, m), e)| {
            let ends: Vec<f64> = [-1.96, 1.96].iter().flat_map(|z| SLOPE.map(|s| (e.mean + z * e.se) / s)).collect();
            let points = Points { mid: e.mean / SLOPE[1], low: ends.iter().copied().fold(f64::INFINITY, f64::min), high: ends.iter().copied().fold(f64::NEG_INFINITY, f64::max) };
            RadarMonth { chain: CHAINS[chain].into(), month: m / 12 * 100 + m % 12 + 1, points }
        })
        .collect()
}

/// What the contracts say about one chain in one month. 100 means the same visits as a year earlier.
#[derive(Clone, Copy, Debug, Default)]
struct Contracts {
    implied: Option<f64>,
    official: Option<f64>,
}

type Board = BTreeMap<(i32, usize), Contracts>;

/// The average the prices imply: each price is the chance of ending above its level.
fn implied(mut levels: Vec<(f64, f64)>) -> Option<f64> {
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    if levels.len() < 4 || levels[0].1 < 0.6 || levels.last()?.1 > 0.4 {
        return None;
    }
    let mut mean = levels[0].0 - 1.5 * (1.0 - levels[0].1);
    let mut cap = 1.0_f64;
    let mut before: Option<(f64, f64)> = None;
    for (level, chance) in levels {
        cap = cap.min(chance);
        if let Some((l, c)) = before {
            mean += (level - l) * (c + cap) / 2.0;
        }
        before = Some((level, cap));
    }
    Some(mean + 1.5 * cap)
}

fn month_of(rules: &str) -> Option<i32> {
    let words: Vec<&str> = rules.split(|c: char| !c.is_alphanumeric()).collect();
    words.windows(2).find_map(|w| {
        let year: i32 = w[1].parse().ok().filter(|y| (2020..2100).contains(y))?;
        let month: chrono::Month = w[0].parse().ok()?;
        Some(year * 100 + month.number_from_month() as i32)
    })
}

fn fetch() -> Result<Board> {
    let mut board = Board::new();
    for (chain, series) in SERIES.iter().enumerate() {
        let mut levels: HashMap<i32, Vec<(f64, f64)>> = HashMap::new();
        for status in ["open", "settled"] {
            let answer = http::get(&format!("https://api.elections.kalshi.com/trade-api/v2/markets?series_ticker={series}&status={status}&limit=400"), 3)?;
            for m in answer["markets"].as_array().into_iter().flatten() {
                let number = |key: &str| -> Option<f64> { m[key].as_f64().or_else(|| m[key].as_str()?.parse().ok()) };
                let Some(month) = m["rules_primary"].as_str().and_then(month_of) else { continue };
                let entry = board.entry((month, chain)).or_default();
                if status == "settled" {
                    entry.official = number("expiration_value").filter(|v| *v > 20.0).or(entry.official);
                } else if let (Some(level), Some(bid), Some(ask)) = (number("floor_strike"), number("yes_bid_dollars"), number("yes_ask_dollars")) {
                    levels.entry(month).or_default().push((level, (bid + ask) / 2.0));
                }
            }
        }
        for (month, list) in levels {
            board.entry((month, chain)).or_default().implied = implied(list);
        }
    }
    Ok(board)
}

/// Prices are reused for ten minutes, to be gentle on a free service.
fn board() -> Result<Board> {
    static CACHE: Mutex<Option<(Instant, Board)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, board)) = cache.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(600)) {
        let _ = at;
        return Ok(board.clone());
    }
    let fresh = fetch()?;
    *cache = Some((Instant::now(), fresh.clone()));
    Ok(fresh)
}

#[derive(Serialize)]
pub struct MarketView {
    pub online: bool,
    pub months: Vec<MonthView>,
}

#[derive(Serialize)]
pub struct MonthView {
    pub month: i32,
    /// "frozen" before the result, "live" while still moving, "after" when worked out later.
    pub kind: &'static str,
    pub made_at: Option<String>,
    pub rows: Vec<RowView>,
}

#[derive(Serialize)]
pub struct RowView {
    pub chain: String,
    pub radar: Option<Points>,
    pub market: Option<f64>,
    pub official: Option<f64>,
    pub official_index: Option<f64>,
    pub digest: Option<String>,
}

/// Differences from the average, but only when every listed chain has a number.
fn centred(values: &[Option<f64>]) -> Vec<Option<f64>> {
    let known: Vec<f64> = values.iter().flatten().copied().collect();
    if known.len() < 2 {
        return vec![None; values.len()];
    }
    let mean = known.iter().sum::<f64>() / known.len() as f64;
    values.iter().map(|v| v.map(|v| v - mean)).collect()
}

struct Frozen {
    points: Points,
    market: Option<f64>,
    made_at: String,
    digest: String,
}

pub fn view(app: &str) -> AppResult<MarketView> {
    let db = app_db(app)?;
    let evidence: Option<String> = db.query_row("SELECT evidence FROM snapshot ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).ok();
    let radar: Vec<RadarMonth> = evidence.and_then(|e| serde_json::from_str::<Value>(&e).ok()).and_then(|e| serde_json::from_value(e["months"].clone()).ok()).unwrap_or_default();
    let mut frozen: HashMap<(i32, String), Frozen> = HashMap::new();
    let mut query = db.prepare("SELECT month, chain, points, low, high, market, madeAt, digest FROM forecast")?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        frozen.insert((r.get(0)?, r.get(1)?), Frozen { points: Points { mid: r.get(2)?, low: r.get(3)?, high: r.get(4)? }, market: r.get(5)?, made_at: r.get(6)?, digest: r.get(7)? });
    }
    let (board, online) = board().map_or_else(|_| (Board::new(), false), |b| (b, true));
    let mut months: Vec<i32> = radar.iter().map(|r| r.month).chain(board.keys().map(|k| k.0)).chain(frozen.keys().map(|k| k.0)).collect();
    months.sort_unstable();
    months.dedup();
    let mut out = vec![];
    for month in months.into_iter().rev() {
        let contracts: Vec<Contracts> = (0..5).map(|c| board.get(&(month, c)).copied().unwrap_or_default()).collect();
        if contracts.iter().all(|c| c.implied.is_none() && c.official.is_none()) {
            continue;
        }
        let market = centred(&contracts.iter().map(|c| c.implied).collect::<Vec<_>>());
        let official = centred(&contracts.iter().map(|c| c.official).collect::<Vec<_>>());
        let settled = official.iter().any(Option::is_some);
        let kept = |c: usize| frozen.get(&(month, CHAINS[c].to_string()));
        let kind = if kept(0).is_some() { "frozen" } else if settled { "after" } else { "live" };
        // With some official numbers missing, the radar is centred on the same chains.
        let raw: Vec<Option<Points>> = (0..5).map(|c| kept(c).map(|f| f.points).or_else(|| radar.iter().find(|r| r.month == month && r.chain == CHAINS[c]).map(|r| r.points)).filter(|_| !settled || official[c].is_some())).collect();
        let shift = { let v: Vec<f64> = raw.iter().flatten().map(|p| p.mid).collect(); if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 } };
        let rows = (0..5)
            .map(|c| RowView {
                chain: CHAINS[c].into(),
                radar: raw[c].map(|p| Points { mid: p.mid - shift, low: p.low - shift, high: p.high - shift }),
                market: kept(c).and_then(|f| f.market).or(market[c]),
                official: official[c],
                official_index: contracts[c].official,
                digest: kept(c).map(|f| f.digest.clone()),
            })
            .collect();
        out.push(MonthView { month, kind, made_at: kept(0).map(|f| f.made_at.clone()), rows });
    }
    Ok(MarketView { online, months: out })
}

/// Stores this month's radar numbers before the official ones exist. A stored forecast is never changed.
pub fn freeze(app: &str, looks: &Looks) -> AppResult<String> {
    let today = Utc::now().date_naive();
    if today.day() < FREEZE_FROM_DAY {
        return Ok(format!("forecasts are stored from day {FREEZE_FROM_DAY} of the month"));
    }
    let month = today.year() * 100 + today.month() as i32;
    let found: Vec<RadarMonth> = radar_months(looks, 1).into_iter().filter(|r| r.month == month).collect();
    if found.len() < 5 {
        return Ok("not enough radar passes this month yet".into());
    }
    let market = board().map(|b| centred(&(0..5).map(|c| b.get(&(month, c)).and_then(|x| x.implied)).collect::<Vec<_>>())).unwrap_or_else(|_| vec![None; 5]);
    let (db, at) = (app_db(app)?, now());
    let mut added = 0;
    for r in &found {
        let chain = CHAINS.iter().position(|c| *c == r.chain).unwrap();
        let text = format!("{} {month} {:.4} {:.4} {:.4} {:?} {at}", r.chain, r.points.mid, r.points.low, r.points.high, market[chain]);
        let digest: String = Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        added += db.execute(
            "INSERT OR IGNORE INTO forecast (chain, month, points, low, high, market, madeAt, digest) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![r.chain, month, r.points.mid, r.points.low, r.points.high, market[chain], at, digest],
        )?;
    }
    Ok(if added > 0 { format!("stored {added} forecasts for {month}") } else { format!("forecasts for {month} were already stored") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_imply_an_average() {
        let sure = implied(vec![(98.0, 1.0), (100.0, 1.0), (102.0, 0.0), (104.0, 0.0)]).unwrap();
        assert!((sure - 101.0).abs() < 1e-9, "{sure}");
        assert!(implied(vec![(98.0, 0.5), (100.0, 0.4), (102.0, 0.2), (104.0, 0.0)]).is_none(), "the lowest level must be likely");
    }

    #[test]
    fn reads_the_month_from_the_rules() {
        assert_eq!(month_of("traffic for Walmart is above 110.5 index points at December 2026, the market resolves"), Some(202612));
        assert_eq!(month_of("no date here"), None);
    }
}
