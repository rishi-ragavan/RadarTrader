//! Pretend orders at real prices, held back by the safety checks.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Context;
use chrono::Utc;
use rusqlite::{params, ErrorCode};
use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::http;
use crate::looks::retail_quarter;
use crate::refresh::{app_db, now};
use crate::views;

const TICKERS: [(&str, &str); 5] = [("Walmart", "WMT"), ("Target", "TGT"), ("HomeDepot", "HD"), ("Lowes", "LOW"), ("Costco", "COST")];
const AMOUNT: f64 = 1_000.0;
/// Standard errors a change must reach before it counts.
const SURE: f64 = 2.0;

pub fn ticker(chain: &str) -> Option<&'static str> {
    TICKERS.iter().find(|t| t.0 == chain).map(|t| t.1)
}

#[derive(Serialize)]
pub struct Proposal {
    pub chain: String,
    pub ticker: &'static str,
    pub quarter: i32,
    pub db: f64,
    pub sureness: f64,
    /// buy, short or none
    pub side: &'static str,
    pub reason: &'static str,
}

#[derive(Serialize)]
pub struct Desk {
    /// True while the safety checks say not to trade.
    pub blocked: bool,
    pub quarter: Option<i32>,
    pub rule: String,
    pub proposals: Vec<Proposal>,
}

fn decide(db: f64, se: f64, roof: Option<(f64, f64)>, reverse: bool) -> (&'static str, &'static str) {
    if db.abs() < SURE * se {
        ("none", "Too close to call")
    } else if roof.is_some_and(|(r, s)| r.abs() >= SURE * s) {
        ("none", "The roofs moved too, so this may not be cars")
    } else if (db > 0.0) != reverse {
        ("buy", if db > 0.0 { "Lots look fuller than a year ago" } else { "Lots look emptier than a year ago" })
    } else {
        ("short", if db > 0.0 { "Lots look fuller than a year ago" } else { "Lots look emptier than a year ago" })
    }
}

fn is_reverse(rule: &str) -> AppResult<bool> {
    match rule {
        "follow" => Ok(false),
        "reverse" => Ok(true),
        _ => Err(AppError::new(422, "The rule must be follow or reverse.")),
    }
}

/// What the rule says about the last finished quarter.
pub fn desk(app: &str, rule: &str) -> AppResult<Desk> {
    let reverse = is_reverse(rule)?;
    let db = app_db(app)?;
    let blocked = views::overview(app)?["blocked"] == true;      // one definition, so the page and the desk cannot disagree
    let current = retail_quarter(Utc::now().date_naive());
    let quarter: Option<i32> = db.query_row("SELECT max(quarter) FROM chain_quarter WHERE quarter<?1", [current], |r| r.get(0))?;
    let mut query = db.prepare("SELECT chain, lot, lotSe, roof, roofSe FROM chain_quarter WHERE quarter=?1 ORDER BY lot DESC")?;
    let proposals = query
        .query_map([quarter], |r| {
            let (chain, change, se): (String, f64, f64) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let (side, reason) = decide(change, se, r.get::<_, Option<f64>>(3)?.zip(r.get(4)?), reverse);
            Ok(Proposal { ticker: ticker(&chain).unwrap_or("?"), chain, quarter: quarter.unwrap_or(0), db: change, sureness: change.abs() / se, side, reason })
        })?
        .collect::<Result<_, _>>()?;
    Ok(Desk { blocked, quarter, rule: rule.into(), proposals })
}

/// Latest price from a free, slightly delayed source, reused for five minutes.
fn price(ticker: &str) -> AppResult<f64> {
    static CACHE: Mutex<Option<HashMap<String, (Instant, f64)>>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_default();
    if let Some((_, p)) = cache.get(ticker).filter(|(at, _)| at.elapsed() < Duration::from_secs(300)) {
        return Ok(*p);
    }
    let answer = http::get(&format!("https://query1.finance.yahoo.com/v8/finance/chart/{ticker}?interval=1d&range=1d"), 3);
    let found = answer.and_then(|a| a["chart"]["result"][0]["meta"]["regularMarketPrice"].as_f64().filter(|p| *p > 0.0).context("no price in the answer"));
    let p = found.map_err(|e| AppError::new(503, format!("No price for {ticker} right now, so nothing was changed ({e})")))?;
    cache.insert(ticker.into(), (Instant::now(), p));
    Ok(p)
}

pub fn place(app: &str, chain: &str, rule: &str, override_checks: bool) -> AppResult<i64> {
    let desk = desk(app, rule)?;
    let order = desk.proposals.iter().find(|p| p.chain == chain).ok_or_else(|| AppError::missing("That chain"))?;
    if order.side == "none" {
        return Err(AppError::new(409, format!("The rule says no trade: {}.", order.reason.to_lowercase())));
    }
    if desk.blocked && !override_checks {
        return Err(AppError::new(409, "The safety checks have not passed, so this order is held back."));
    }
    let paid = price(order.ticker)?;
    let result = app_db(app)?.query_row(
        "INSERT INTO practice_order (key, chain, ticker, quarter, rule, side, amount, overridden, price, placedAt) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) RETURNING id",
        params![format!("{chain}-{}-{rule}", order.quarter), chain, order.ticker, order.quarter, rule, order.side, AMOUNT, desk.blocked, paid, now()],
        |r| r.get(0),
    );
    result.map_err(|e| match e.sqlite_error_code() {
        Some(ErrorCode::ConstraintViolation) => AppError::new(409, "That order was already placed."),
        _ => e.into(),
    })
}

pub fn close(app: &str, id: i64) -> AppResult<()> {
    let db = app_db(app)?;
    let ticker: String = db.query_row("SELECT ticker FROM practice_order WHERE id=?1 AND closedAt IS NULL", [id], |r| r.get(0)).map_err(|_| AppError::missing("An open order with that number"))?;
    db.execute("UPDATE practice_order SET closePrice=?2, closedAt=?3 WHERE id=?1 AND closedAt IS NULL", params![id, price(&ticker)?, now()])?;
    Ok(())
}

pub fn remove(app: &str, id: i64) -> AppResult<()> {
    match app_db(app)?.execute("DELETE FROM practice_order WHERE id=?1", [id])? {
        0 => Err(AppError::missing("That order")),
        _ => Ok(()),
    }
}

#[derive(Serialize)]
pub struct Order {
    pub id: i64,
    pub chain: String,
    pub ticker: String,
    pub quarter: i32,
    pub rule: String,
    pub side: String,
    pub amount: f64,
    pub overridden: bool,
    pub price: f64,
    pub placed_at: String,
    pub closed_at: Option<String>,
    /// The closing price, or the latest one for an open order.
    pub latest: Option<f64>,
    pub result: Option<f64>,
}

fn result(side: &str, amount: f64, from: f64, to: f64) -> f64 {
    amount * (to / from - 1.0) * if side == "short" { -1.0 } else { 1.0 }
}

pub fn orders(app: &str) -> AppResult<Vec<Order>> {
    let db = app_db(app)?;
    let mut query = db.prepare("SELECT id, chain, ticker, quarter, rule, side, amount, overridden, price, placedAt, closedAt, closePrice FROM practice_order ORDER BY id DESC")?;
    let mut list: Vec<Order> = query
        .query_map([], |r| {
            Ok(Order { id: r.get(0)?, chain: r.get(1)?, ticker: r.get(2)?, quarter: r.get(3)?, rule: r.get(4)?, side: r.get(5)?, amount: r.get(6)?, overridden: r.get(7)?, price: r.get(8)?, placed_at: r.get(9)?, closed_at: r.get(10)?, latest: r.get(11)?, result: None })
        })?
        .collect::<Result<_, _>>()?;
    for o in &mut list {
        o.latest = o.latest.or_else(|| price(&o.ticker).ok());
        o.result = o.latest.map(|now| result(&o.side, o.amount, o.price, now));
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule() {
        assert_eq!(decide(0.2, 0.05, None, false).0, "buy");
        assert_eq!(decide(-0.2, 0.05, None, false).0, "short");
        assert_eq!(decide(0.2, 0.05, None, true).0, "short");
        assert_eq!(decide(0.09, 0.05, None, false).0, "none");
        assert_eq!(decide(0.2, 0.05, Some((0.2, 0.05)), false).0, "none", "roofs moved as well");
    }

    #[test]
    fn a_short_gains_when_the_price_falls() {
        assert_eq!(result("short", 1000.0, 100.0, 90.0).round(), 100.0);
        assert_eq!(result("buy", 1000.0, 100.0, 90.0).round(), -100.0);
    }
}
