//! Rebuilds everything the app shows from the raw readings.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::json;

use crate::evidence;
use crate::geo::Ring;
use crate::index::{gates, Gates};
use crate::looks::{Looks, CHAINS};
use crate::market;

/// One entry of the frozen site list.
#[derive(Deserialize)]
pub struct Site {
    pub store: String,
    pub chain: String,
    pub cell: String,
    pub lat: f64,
    pub lon: f64,
    pub lot: Ring,
    pub roof: Ring,
    pub lot_m2: f64,
}

pub fn sites(path: &str) -> Result<Vec<Site>> {
    Ok(serde_json::from_slice(&std::fs::read(path).with_context(|| format!("cannot read {path}"))?)?)
}

pub fn area_names() -> HashMap<String, String> {
    serde_json::from_str(include_str!("areas.json")).expect("areas.json is checked in")
}

/// Opens the app's database. Prisma creates it, so a missing table means migrations have not run.
pub fn app_db(path: &str) -> Result<Connection> {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE).with_context(|| format!("{path} is missing: run `npm run db` first"))?;
    db.busy_timeout(std::time::Duration::from_secs(30))?;
    db.pragma_update(None, "foreign_keys", true)?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    Ok(db)
}

pub fn now() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn run(signal: &str, lots: &str, app: &str) -> Result<Gates> {
    let looks = Looks::load(signal)?;
    let looks = looks.filter(|r| r.day >= chrono::NaiveDate::from_ymd_opt(2018, 1, 1).unwrap());
    let rebuilt = looks.rebuilt();
    let (lot, roof, checks) = gates(&looks.clean());
    let mut evidence = serde_json::to_value(evidence::gather(&looks))?;
    evidence["months"] = serde_json::to_value(market::radar_months(&looks.clean(), 6))?;
    let mut histories = evidence::histories(&looks);
    let ids: HashMap<&str, u32> = looks.stores.iter().enumerate().map(|(i, s)| (s.as_str(), i as u32)).collect();
    let names = area_names();

    let mut db = app_db(app)?;
    let tx = db.transaction()?;
    tx.execute_batch("DELETE FROM store; DELETE FROM chain_quarter;")?;
    let mut stores = 0;
    for site in sites(lots)? {
        let Some(id) = ids.get(site.store.as_str()) else { continue };
        let history = histories.remove(id).unwrap_or_default();
        let holidays: Vec<_> = history.holidays.iter().map(|(d, v)| json!([d.to_string(), v])).collect();
        tx.execute(
            "INSERT INTO store VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                site.store,
                site.chain,
                names.get(&site.cell).unwrap_or(&site.cell),
                site.lat,
                site.lon,
                site.lot_m2.round() as i64,
                serde_json::to_string(&site.lot)?,
                serde_json::to_string(&site.roof)?,
                rebuilt.contains(id),
                json!({ "lot": history.lot, "roof": history.roof }).to_string(),
                serde_json::to_string(&holidays)?,
            ],
        )?;
        stores += 1;
    }
    for (&(chain, quarter), e) in &lot {
        let r = roof.get(&(chain, quarter));
        tx.execute("INSERT INTO chain_quarter VALUES (?1,?2,?3,?4,?5,?6,?7)", params![CHAINS[chain], quarter, e.mean, e.se, r.map(|r| r.mean), r.map(|r| r.se), e.cells as i64])?;
    }
    let areas = looks.rows.iter().map(|r| r.cell).collect::<HashSet<_>>().len() as i64;
    let last = looks.rows.iter().map(|r| r.day).max().context("there are no readings yet")?;
    tx.execute(
        "INSERT INTO snapshot (builtAt, readings, areas, areasTotal, stores, leftOut, lastPass, gates, evidence) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![now(), looks.rows.len() as i64, areas, names.len() as i64, stores, rebuilt.len() as i64, last.to_string(), serde_json::to_string(&checks)?, serde_json::to_string(&evidence)?],
    )?;
    tx.commit()?;
    Ok(checks)
}
