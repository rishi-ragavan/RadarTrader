//! Loads the raw radar readings and applies the cleaning rules.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use chrono::{DateTime, Datelike, NaiveDate};
use rusqlite::{Connection, OpenFlags};

pub const CHAINS: [&str; 5] = ["Costco", "HomeDepot", "Lowes", "Target", "Walmart"];
pub const COSTCO: usize = 0;

/// A roof that moved more than this between any two years marks a store that was built or rebuilt.
/// Frozen 2026-12-23, after looking only at the areas in `SEEN`.
const REBUILT_DB: f64 = 2.0;

/// The areas looked at before the cleaning rules were fixed. Every other area is a fair test.
pub const SEEN: [&str; 25] = include!("seen.in");

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Kind {
    Lot,
    Roof,
}

/// One store outline on one evening pass.
#[derive(Clone, Debug)]
pub struct Look {
    pub store: u32,
    pub cell: u32,
    pub chain: usize,
    pub kind: Kind,
    pub orbit: i32,
    /// Local date at the store.
    pub day: NaiveDate,
    /// Retail quarter: year * 4 + (0..3), where February to April is 0.
    pub quarter: i32,
    /// The store is shut (or closing) on this holiday.
    pub closed: bool,
    pub db: f64,
}

impl Look {
    pub fn weekday(&self) -> usize {
        self.day.weekday().num_days_from_monday() as usize
    }
    pub fn weekend(&self) -> bool {
        self.weekday() >= 5
    }
    pub fn calendar_quarter(&self) -> i32 {
        self.day.year() * 4 + (self.day.month0() / 3) as i32
    }
}

/// All readings, plus the names behind the numeric ids.
#[derive(Clone, Default)]
pub struct Looks {
    pub rows: Vec<Look>,
    pub stores: Vec<String>,
    pub cells: Vec<String>,
}

pub fn retail_quarter(day: NaiveDate) -> i32 {
    let month = day.year() * 12 + day.month0() as i32 - 1;
    month.div_euclid(12) * 4 + month.rem_euclid(12) / 3
}

/// Easter Sunday (Gauss's algorithm for the Gregorian calendar).
pub fn easter(year: i32) -> NaiveDate {
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    NaiveDate::from_ymd_opt(year, (n / 31) as u32, (n % 31 + 1) as u32).unwrap()
}

/// Fourth Thursday of November.
pub fn thanksgiving(year: i32) -> NaiveDate {
    NaiveDate::from_weekday_of_month_opt(year, 11, chrono::Weekday::Thu, 4).unwrap()
}

pub fn holiday(day: NaiveDate) -> Option<&'static str> {
    if day.month() == 12 && day.day() == 25 {
        Some("Christmas")
    } else if day == thanksgiving(day.year()) {
        Some("Thanksgiving")
    } else if day == easter(day.year()) {
        Some("Easter")
    } else {
        None
    }
}

/// Groups `values` by key and returns the mean of each group.
pub fn means<K: std::hash::Hash + Eq>(pairs: impl Iterator<Item = (K, f64)>) -> HashMap<K, f64> {
    let mut sums: HashMap<K, (f64, f64)> = HashMap::new();
    for (key, value) in pairs {
        let sum = sums.entry(key).or_default();
        sum.0 += value;
        sum.1 += 1.0;
    }
    sums.into_iter().map(|(k, (sum, n))| (k, sum / n)).collect()
}

pub fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}

impl Looks {
    pub fn load(path: &str) -> Result<Self> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut query = db.prepare("SELECT store, kind, cell, chain, orbit, platform, sensed_at, vh_median FROM looks")?;
        let mut out = Looks::default();
        let (mut store_ids, mut cell_ids, mut platforms) = (HashMap::new(), HashMap::new(), HashMap::new());
        // One pass can be cut into overlapping images, so readings of a store on one day are averaged.
        let mut groups: HashMap<(u32, Kind, i32, u32, NaiveDate), (f64, f64, u32, usize)> = HashMap::new();
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let id = |ids: &mut HashMap<String, u32>, name: &str| match ids.get(name) {
                Some(&i) => i,
                None => {
                    let i = ids.len() as u32;
                    ids.insert(name.to_string(), i);
                    i
                }
            };
            let cell_name = row.get_ref(2)?.as_str()?;
            let store = id(&mut store_ids, row.get_ref(0)?.as_str()?);
            let cell = id(&mut cell_ids, cell_name);
            let platform = id(&mut platforms, row.get_ref(5)?.as_str()?);
            let kind = if row.get_ref(1)?.as_str()? == "lot" { Kind::Lot } else { Kind::Roof };
            let name = row.get_ref(3)?.as_str()?;
            let Some(chain) = CHAINS.iter().position(|c| *c == name) else { continue };
            let west: f64 = cell_name.split(',').nth(1).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let utc = DateTime::parse_from_rfc3339(row.get_ref(6)?.as_str()?)?.naive_utc();
            let local = utc + chrono::Duration::nanoseconds(((west + 0.5) / 15.0 * 3600.0 * 1e9) as i64);
            let sum = groups.entry((store, kind, row.get(4)?, platform, local.date())).or_insert((0.0, 0.0, cell, chain));
            sum.0 += row.get::<_, f64>(7)?;
            sum.1 += 1.0;
        }
        out.rows = groups
            .into_iter()
            .map(|((store, kind, orbit, _, day), (sum, n, cell, chain))| Look {
                store,
                cell,
                chain,
                kind,
                orbit,
                day,
                quarter: retail_quarter(day),
                closed: holiday(day).is_some(),
                db: sum / n,
            })
            .collect();
        out.rows.sort_by_key(|r| (r.cell, r.store, r.kind, r.orbit, r.day));
        out.stores = names(store_ids);
        out.cells = names(cell_ids);
        Ok(out)
    }

    pub fn filter(&self, keep: impl Fn(&Look) -> bool) -> Self {
        Looks { rows: self.rows.iter().filter(|r| keep(r)).cloned().collect(), stores: self.stores.clone(), cells: self.cells.clone() }
    }

    /// Stores that were probably built, rebuilt or re-roofed during the record.
    pub fn rebuilt(&self) -> HashSet<u32> {
        let roofs: Vec<&Look> = self.rows.iter().filter(|r| r.kind == Kind::Roof && !r.closed).collect();
        let usual = means(roofs.iter().map(|r| ((r.store, r.orbit), r.db)));
        let odd = |r: &Look| r.db - usual[&(r.store, r.orbit)];
        let mut passes: HashMap<(u32, i32, NaiveDate), Vec<f64>> = HashMap::new();
        for r in &roofs {
            passes.entry((r.cell, r.orbit, r.day)).or_default().push(odd(r));
        }
        let shared: HashMap<_, f64> = passes.into_iter().map(|(k, mut v)| (k, median(&mut v))).collect();
        let mut years: HashMap<(u32, i32), (f64, u32)> = HashMap::new();
        for r in &roofs {
            let sum = years.entry((r.store, r.day.year())).or_default();
            sum.0 += odd(r) - shared[&(r.cell, r.orbit, r.day)];
            sum.1 += 1;
        }
        let mut range: HashMap<u32, (f64, f64)> = HashMap::new();
        for ((store, _), (sum, n)) in years.into_iter().filter(|(_, (_, n))| *n >= 5) {
            let mean = sum / n as f64;
            let r = range.entry(store).or_insert((mean, mean));
            *r = (r.0.min(mean), r.1.max(mean));
        }
        range.into_iter().filter(|(_, (low, high))| high - low > REBUILT_DB).map(|(store, _)| store).collect()
    }

    /// Drops rebuilt stores, and Costco on weekends: it closed at 6 pm, about when the satellite
    /// passes, and moved Saturday closing to 7 pm in mid-2025.
    pub fn clean(&self) -> Self {
        let rebuilt = self.rebuilt();
        self.filter(|r| !rebuilt.contains(&r.store) && !(r.chain == COSTCO && r.weekend()))
    }
}

fn names(ids: HashMap<String, u32>) -> Vec<String> {
    let mut list: Vec<_> = ids.into_iter().collect();
    list.sort_by_key(|(_, i)| *i);
    list.into_iter().map(|(name, _)| name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holidays_fall_on_the_right_days() {
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(easter(2026), date(2026, 4, 5));
        assert_eq!(easter(2019), date(2019, 4, 21));
        assert_eq!(thanksgiving(2026), date(2026, 11, 26));
        assert_eq!(thanksgiving(2025), date(2025, 11, 27));
        assert_eq!(holiday(date(2025, 12, 25)), Some("Christmas"));
        assert_eq!(holiday(date(2025, 12, 24)), None);
    }

    #[test]
    fn retail_quarters_start_in_february() {
        let q = |y, m| retail_quarter(NaiveDate::from_ymd_opt(y, m, 15).unwrap());
        assert_eq!(q(2026, 2), 2026 * 4);
        assert_eq!(q(2026, 10), 2026 * 4 + 2);
        assert_eq!(q(2027, 1), q(2026, 11));
    }
}
