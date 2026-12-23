//! What the radar has been seen to notice: holidays, the weekly rhythm, and Costco's longer Saturday.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::index::estimate;
use crate::looks::{holiday, means, Kind, Look, Looks, CHAINS, COSTCO};

#[derive(Serialize, Debug)]
pub struct Evidence {
    pub holidays: Vec<Holiday>,
    pub week: Vec<Week>,
    pub costco: Vec<CostcoYear>,
}

/// Holiday evenings against ordinary evenings within 45 days at the same stores.
#[derive(Serialize, Debug)]
pub struct Holiday {
    pub holiday: &'static str,
    pub year: i32,
    pub chain: &'static str,
    pub kind: &'static str,
    pub db: f64,
    pub looks: usize,
    pub lower: usize,
}

#[derive(Serialize, Debug)]
pub struct Week {
    pub kind: &'static str,
    pub chain: &'static str,
    /// Monday to Sunday.
    pub days: [f64; 7],
}

/// Costco weekends against Tuesday and Wednesday, July to June.
#[derive(Serialize, Debug)]
pub struct CostcoYear {
    pub from: i32,
    pub saturday: f64,
    pub saturday_range: f64,
    pub sunday: f64,
    pub sunday_range: f64,
}

pub fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Lot => "lot",
        Kind::Roof => "roof",
    }
}

pub fn gather(looks: &Looks) -> Evidence {
    Evidence { holidays: holidays(looks), week: week(looks), costco: costco(looks) }
}

fn holidays(looks: &Looks) -> Vec<Holiday> {
    let mut ordinary: HashMap<(u32, Kind, i32), Vec<(NaiveDate, f64)>> = HashMap::new();
    for r in looks.rows.iter().filter(|r| !r.closed) {
        ordinary.entry((r.store, r.kind, r.orbit)).or_default().push((r.day, r.db));
    }
    let mut groups: BTreeMap<(&str, i32, usize, Kind), Vec<f64>> = BTreeMap::new();
    for r in looks.rows.iter().filter(|r| r.closed) {
        let Some(days) = ordinary.get(&(r.store, r.kind, r.orbit)) else { continue };
        let near: Vec<f64> = days.iter().filter(|(d, _)| (*d - r.day).num_days().abs() <= 45).map(|(_, v)| *v).collect();
        if near.len() >= 3 {
            let gap = r.db - near.iter().sum::<f64>() / near.len() as f64;
            groups.entry((holiday(r.day).unwrap(), r.day.year(), r.chain, r.kind)).or_default().push(gap);
        }
    }
    groups
        .into_iter()
        .map(|((holiday, year, chain, kind), v)| Holiday {
            holiday,
            year,
            chain: CHAINS[chain],
            kind: label(kind),
            db: v.iter().sum::<f64>() / v.len() as f64,
            looks: v.len(),
            lower: v.iter().filter(|d| **d < 0.0).count(),
        })
        .collect()
}

/// Each open-day reading against the same store's average in that calendar quarter.
fn against_quarter(looks: &Looks) -> Vec<(&Look, f64)> {
    let open: Vec<&Look> = looks.rows.iter().filter(|r| !r.closed).collect();
    let key = |r: &Look| (r.store, r.kind, r.orbit, r.calendar_quarter());
    let usual = means(open.iter().map(|r| (key(r), r.db)));
    open.into_iter().map(|r| (r, r.db - usual[&key(r)])).collect()
}

fn week(looks: &Looks) -> Vec<Week> {
    let areas = means(against_quarter(looks).into_iter().map(|(r, v)| ((r.kind, r.chain, r.weekday(), r.cell), v)));
    let days = means(areas.into_iter().map(|((kind, chain, day, _), v)| ((kind, chain, day), v)));
    let row = |kind, chain: usize| Week { kind: label(kind), chain: CHAINS[chain], days: std::array::from_fn(|d| days.get(&(kind, chain, d)).copied().unwrap_or(0.0)) };
    [Kind::Lot, Kind::Roof].into_iter().flat_map(|kind| (0..5).map(move |chain| (kind, chain))).map(|(k, c)| row(k, c)).collect()
}

fn costco(looks: &Looks) -> Vec<CostcoYear> {
    // Years run July to June because the Saturday hours changed at the start of July 2025.
    let rows = against_quarter(looks).into_iter().filter(|(r, _)| r.chain == COSTCO && r.kind == Kind::Lot);
    let days = means(rows.map(|(r, v)| ((r.day.year() - (r.day.month() < 7) as i32, r.cell, r.weekday()), v)));
    let mut years: BTreeMap<i32, (Vec<f64>, Vec<f64>)> = BTreeMap::new();
    let mut areas: Vec<(i32, u32)> = days.keys().map(|k| (k.0, k.1)).collect();
    areas.sort_unstable();
    areas.dedup();
    for (year, cell) in areas {
        let day = |d| days.get(&(year, cell, d));
        let (Some(tue), Some(wed)) = (day(1), day(2)) else { continue };
        let gaps = years.entry(year).or_default();
        gaps.0.extend(day(5).map(|v| v - (tue + wed) / 2.0));
        gaps.1.extend(day(6).map(|v| v - (tue + wed) / 2.0));
    }
    years
        .into_iter()
        .filter(|(_, (sat, sun))| sat.len() >= 15 && sun.len() >= 2)
        .map(|(from, (sat, sun))| {
            let (a, b) = (estimate(&sat), estimate(&sun));
            CostcoYear { from, saturday: a.mean, saturday_range: 1.96 * a.se, sunday: b.mean, sunday_range: 1.96 * b.se }
        })
        .collect()
}

/// Monthly lot and roof brightness of every store, in hundredths of a dB against its own average,
/// from January 2018, plus its holiday evenings.
#[derive(Default, Debug)]
pub struct StoreHistory {
    pub lot: Vec<Option<i32>>,
    pub roof: Vec<Option<i32>>,
    pub holidays: Vec<(NaiveDate, i32)>,
}

pub fn histories(looks: &Looks) -> HashMap<u32, StoreHistory> {
    let usual = means(looks.rows.iter().filter(|r| !r.closed).map(|r| ((r.store, r.kind, r.orbit), r.db)));
    let month = |d: NaiveDate| (d.year() - 2018) * 12 + d.month0() as i32;
    let last = looks.rows.iter().map(|r| month(r.day)).max().unwrap_or(0) as usize;
    let odd = |r: &Look| usual.get(&(r.store, r.kind, r.orbit)).map(|u| (r.db - u) * 100.0);
    let monthly = means(looks.rows.iter().filter(|r| !r.closed && month(r.day) >= 0).filter_map(|r| Some(((r.store, r.kind, month(r.day)), odd(r)?))));
    let mut out: HashMap<u32, StoreHistory> = HashMap::new();
    for ((store, kind, m), v) in monthly {
        let h = out.entry(store).or_default();
        let line = if kind == Kind::Lot { &mut h.lot } else { &mut h.roof };
        line.resize(last + 1, None);
        line[m as usize] = Some(v.round_ties_even() as i32);
    }
    for r in looks.rows.iter().filter(|r| r.closed && r.kind == Kind::Lot) {
        if let Some(v) = odd(r) {
            out.entry(r.store).or_default().holidays.push((r.day, v.round_ties_even() as i32));
        }
    }
    out.values_mut().for_each(|h| h.holidays.sort());
    out
}
