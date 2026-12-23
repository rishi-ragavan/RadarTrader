//! The chain index and the go/no-go checks.
//!
//! Inside each area: `reading = store on this orbit + pass + chain in this quarter + noise`.
//! The pass term absorbs weather and satellite calibration, so only differences between chains survive.
//! Areas are independent, so the spread across areas gives an honest margin of error.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use serde::Serialize;

use crate::looks::{means, Kind, Look, Looks, CHAINS, COSTCO};

pub const MIN_CELLS: usize = 8;
const ROOF_LIMIT: f64 = 0.03;

/// Change against the same period a year earlier, relative to the other chains, in one area.
#[derive(Clone, Copy, Debug)]
pub struct Change {
    pub cell: u32,
    pub chain: usize,
    pub period: i32,
    pub db: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Estimate {
    pub mean: f64,
    pub se: f64,
    pub cells: usize,
}

pub type Index = BTreeMap<(usize, i32), Estimate>;

#[derive(Clone, Debug, Serialize, Default)]
pub struct Gates {
    pub areas: usize,
    pub saturday: Option<Saturday>,
    pub drift: Option<Drift>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Saturday {
    pub db: f64,
    pub se: f64,
    pub pass: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Drift {
    pub roof_sd: f64,
    pub lot_sd: f64,
    pub split_lot: f64,
    pub split_roof: f64,
    pub pass: bool,
}

/// Chain effects per period for one area, centred on the average chain. Empty if the area cannot say.
fn chain_effects(rows: &[&Look], period: impl Fn(&Look) -> i32) -> BTreeMap<i32, [f64; 5]> {
    // Every pass must compare all chains; at weekends Costco may be missing.
    let mut present: HashMap<(i32, NaiveDate), HashSet<usize>> = HashMap::new();
    for r in rows {
        present.entry((r.orbit, r.day)).or_default().insert(r.chain);
    }
    let rows: Vec<&&Look> = rows.iter().filter(|r| present[&(r.orbit, r.day)].len() >= CHAINS.len() - r.weekend() as usize).collect();
    if rows.is_empty() {
        return BTreeMap::new();
    }

    let mut keys: Vec<(usize, i32)> = rows.iter().map(|r| (r.chain, period(r))).collect();
    keys.sort_unstable();
    keys.dedup();
    let (n, k) = (rows.len(), keys.len());
    let column: Vec<usize> = rows.iter().map(|r| keys.binary_search(&(r.chain, period(r))).unwrap()).collect();
    let (stores, n_stores) = number(rows.iter().map(|r| (r.store, r.orbit)));
    let (passes, n_passes) = number(rows.iter().map(|r| (r.day, r.orbit)));

    // Column 0 holds the readings, the rest one indicator per chain and period.
    let width = k + 1;
    let mut z = vec![0.0; n * width];
    for (i, r) in rows.iter().enumerate() {
        z[i * width] = r.db;
        z[i * width + 1 + column[i]] = 1.0;
    }
    sweep(&mut z, width, &[(&stores, n_stores), (&passes, n_passes)]);

    let effects = least_squares(&z, width);
    let mut table: BTreeMap<i32, [f64; 5]> = BTreeMap::new();
    for (&(chain, period), effect) in keys.iter().zip(effects) {
        table.entry(period).or_insert([f64::NAN; 5])[chain] = effect;
    }
    table.retain(|_, row| row.iter().all(|v| v.is_finite()));
    for row in table.values_mut() {
        let mean = row.iter().sum::<f64>() / 5.0;
        row.iter_mut().for_each(|v| *v -= mean);
    }
    table
}

fn number<K: std::hash::Hash + Eq>(keys: impl Iterator<Item = K>) -> (Vec<usize>, usize) {
    let mut ids = HashMap::new();
    let list = keys
        .map(|key| {
            let next = ids.len();
            *ids.entry(key).or_insert(next)
        })
        .collect();
    (list, ids.len())
}

/// Removes both sets of group means by alternating until nothing changes.
fn sweep(z: &mut [f64], width: usize, groups: &[(&Vec<usize>, usize)]) {
    let sizes: Vec<Vec<f64>> = groups
        .iter()
        .map(|(ids, n)| {
            let mut count = vec![0.0; *n];
            ids.iter().for_each(|&g| count[g] += 1.0);
            count
        })
        .collect();
    for _ in 0..200 {
        let mut largest: f64 = 0.0;
        let before = z.to_vec();
        for ((ids, n), size) in groups.iter().zip(&sizes) {
            let mut mean = vec![0.0; n * width];
            for (row, &g) in z.chunks_exact(width).zip(ids.iter()) {
                mean[g * width..(g + 1) * width].iter_mut().zip(row).for_each(|(m, v)| *m += v);
            }
            for (row, &g) in z.chunks_exact_mut(width).zip(ids.iter()) {
                row.iter_mut().zip(&mean[g * width..(g + 1) * width]).for_each(|(v, m)| *v -= m / size[g]);
            }
        }
        for (now, old) in z.iter().zip(&before) {
            largest = largest.max((now - old).abs());
        }
        if largest < 1e-7 {
            break;
        }
    }
}

/// Least squares of column 0 on the others. The system is singular by design (a chain's level and a
/// store's level cannot be separated), and a tiny ridge picks one solution; year-on-year differences
/// are the same for all of them.
fn least_squares(z: &[f64], width: usize) -> Vec<f64> {
    let k = width - 1;
    let mut a = vec![0.0; k * k];
    let mut b = vec![0.0; k];
    for row in z.chunks_exact(width) {
        let (y, x) = (row[0], &row[1..]);
        for i in 0..k {
            if x[i] == 0.0 {
                continue;
            }
            b[i] += x[i] * y;
            for j in 0..=i {
                a[i * k + j] += x[i] * x[j];
            }
        }
    }
    let ridge = 1e-9 * (0..k).map(|i| a[i * k + i]).fold(0.0, f64::max).max(1e-9);
    for i in 0..k {
        a[i * k + i] += ridge;
    }
    // Cholesky, then forward and back substitution.
    for i in 0..k {
        for j in 0..=i {
            let dot: f64 = (0..j).map(|p| a[i * k + p] * a[j * k + p]).sum();
            let left = a[i * k + j] - dot;
            a[i * k + j] = if i == j { left.max(1e-300).sqrt() } else { left / a[j * k + j] };
        }
    }
    for i in 0..k {
        let dot: f64 = (0..i).map(|p| a[i * k + p] * b[p]).sum();
        b[i] = (b[i] - dot) / a[i * k + i];
    }
    for i in (0..k).rev() {
        let dot: f64 = (i + 1..k).map(|p| a[p * k + i] * b[p]).sum();
        b[i] = (b[i] - dot) / a[i * k + i];
    }
    b
}

/// Year-on-year changes in every area, computed on all processor cores.
pub fn changes(looks: &Looks, kind: Kind, per_year: i32, period: impl Fn(&Look) -> i32 + Sync) -> Vec<Change> {
    let mut areas: BTreeMap<u32, Vec<&Look>> = BTreeMap::new();
    for r in looks.rows.iter().filter(|r| r.kind == kind && !r.closed) {
        areas.entry(r.cell).or_default().push(r);
    }
    let areas: Vec<_> = areas.into_iter().collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<Change> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut found = vec![];
                    while let Some((cell, rows)) = areas.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let table = chain_effects(rows, &period);
                        for (&p, now) in &table {
                            let Some(before) = table.get(&(p - per_year)) else { continue };
                            found.extend((0..5).map(|chain| Change { cell: *cell, chain, period: p, db: now[chain] - before[chain] }));
                        }
                    }
                    found
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    out.sort_by_key(|c| (c.cell, c.period, c.chain));
    out
}

/// Mean and standard error across areas, for every chain and period with enough of them.
pub fn estimates(changes: &[Change]) -> Index {
    let mut groups: BTreeMap<(usize, i32), Vec<f64>> = BTreeMap::new();
    for c in changes {
        groups.entry((c.chain, c.period)).or_default().push(c.db);
    }
    groups.into_iter().filter(|(_, v)| v.len() >= MIN_CELLS).map(|(key, v)| (key, estimate(&v))).collect()
}

pub fn estimate(v: &[f64]) -> Estimate {
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    Estimate { mean, se: (variance(v) / v.len() as f64).sqrt(), cells: v.len() }
}

fn variance(v: &[f64]) -> f64 {
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (v.len() as f64 - 1.0)
}

fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let (ma, mb) = (a.iter().sum::<f64>() / a.len() as f64, b.iter().sum::<f64>() / b.len() as f64);
    let dot = |x: &[f64], mx: f64, y: &[f64], my: f64| x.iter().zip(y).map(|(p, q)| (p - mx) * (q - my)).sum::<f64>();
    dot(a, ma, b, mb) / (dot(a, ma, a, ma) * dot(b, mb, b, mb)).sqrt()
}

/// Movement left after taking out what sampling noise alone would cause.
fn true_sd(index: &Index) -> f64 {
    let values: Vec<f64> = index.values().map(|e| e.mean).collect();
    let noise = index.values().map(|e| e.se * e.se).sum::<f64>() / index.len() as f64;
    (variance(&values) - noise).max(0.0).sqrt()
}

/// How well two random halves of the areas agree, averaged over many splits.
fn split_half(changes: &[Change], cells: &[u32]) -> f64 {
    let mut random = 0x9E37_79B9_7F4A_7C15_u64;
    let mut draw = move |n: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % n as u64) as usize
    };
    let mut order = cells.to_vec();
    let mut total = 0.0;
    const SPLITS: usize = 400;
    for _ in 0..SPLITS {
        for i in (1..order.len()).rev() {
            order.swap(i, draw(i + 1));
        }
        let half: HashSet<u32> = order[..order.len() / 2].iter().copied().collect();
        let side = |inside: bool| means(changes.iter().filter(|c| half.contains(&c.cell) == inside).map(|c| ((c.chain, c.period), c.db)));
        let (a, b) = (side(true), side(false));
        let pairs: Vec<(f64, f64)> = a.iter().filter_map(|(k, v)| b.get(k).map(|w| (*v, *w))).collect();
        total += correlation(&pairs.iter().map(|p| p.0).collect::<Vec<_>>(), &pairs.iter().map(|p| p.1).collect::<Vec<_>>());
    }
    total / SPLITS as f64
}

/// Does a partly fuller lot read higher? Saturday against Tuesday and Wednesday, lot minus its own roof.
fn saturday(looks: &Looks) -> Option<Saturday> {
    let mut pairs: HashMap<(u32, u32, i32, NaiveDate), ([f64; 2], [f64; 2], i32, usize)> = HashMap::new();
    for r in looks.rows.iter().filter(|r| !r.closed && r.chain != COSTCO) {
        let p = pairs.entry((r.cell, r.store, r.orbit, r.day)).or_insert(([0.0; 2], [0.0; 2], r.calendar_quarter(), r.weekday()));
        p.0[r.kind as usize] += r.db;
        p.1[r.kind as usize] += 1.0;
    }
    let rows: Vec<_> = pairs.into_iter().filter(|(_, (_, n, ..))| n[0] > 0.0 && n[1] > 0.0).map(|((cell, store, orbit, _), (s, n, q, day))| (cell, (store, orbit, q), day, s[0] / n[0] - s[1] / n[1])).collect();
    let usual = means(rows.iter().map(|r| (r.1, r.3)));
    let group = |days: &[usize]| means(rows.iter().filter(|r| days.contains(&r.2)).map(|r| (r.0, r.3 - usual[&r.1])));
    let (sat, mid) = (group(&[5]), group(&[1, 2]));
    let gaps: Vec<f64> = sat.iter().filter_map(|(cell, v)| mid.get(cell).map(|m| v - m)).collect();
    (gaps.len() > 2).then(|| {
        let e = estimate(&gaps);
        Saturday { db: e.mean, se: e.se, pass: e.mean > 1.96 * e.se }
    })
}

/// The lot index, the roof index and the verdicts.
pub fn gates(looks: &Looks) -> (Index, Index, Gates) {
    let lots = changes(looks, Kind::Lot, 4, |r| r.quarter);
    let roofs = changes(looks, Kind::Roof, 4, |r| r.quarter);
    let (lot, roof) = (estimates(&lots), estimates(&roofs));
    let areas = looks.rows.iter().map(|r| r.cell).collect::<HashSet<_>>().len();
    let mut result = Gates { areas, saturday: saturday(looks), drift: None };
    if lot.len() >= 10 {
        let mut cells: Vec<u32> = lots.iter().map(|c| c.cell).collect();
        cells.dedup();
        let (split_lot, split_roof) = (split_half(&lots, &cells), split_half(&roofs, &cells));
        let roof_sd = true_sd(&roof);
        // "Clearly positive" is read as above 0.3.
        let pass = roof_sd < ROOF_LIMIT && split_lot > split_roof && split_lot > 0.3;
        result.drift = Some(Drift { roof_sd, lot_sd: true_sd(&lot), split_lot, split_roof, pass });
    }
    (lot, roof, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::{holiday, retail_quarter};

    /// Repeatable bell-curve noise.
    struct Noise(u64);
    impl Noise {
        fn uniform(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        }
        fn normal(&mut self, sd: f64) -> f64 {
            sd * (-2.0 * (1.0 - self.uniform()).ln()).sqrt() * (std::f64::consts::TAU * self.uniform()).cos()
        }
    }

    /// Fake readings with a known answer: shared weather, a 0.3 dB satellite step, Costco closing early
    /// at weekends until its hours change, and one store built halfway through.
    fn planted(noise: &mut Noise) -> (Looks, HashMap<(usize, i32), f64>) {
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let mut signal = HashMap::new();
        for chain in 0..5 {
            for q in 2020 * 4..2023 * 4 {
                signal.insert((chain, q), noise.normal(0.3));
            }
        }
        let mut looks = Looks::default();
        for cell in 0..30u32 {
            looks.cells.push(cell.to_string());
            let days: Vec<NaiveDate> = (0..91).map(|i| date(2020, 2, 3) + chrono::Duration::days(12 * i)).collect();
            let weather: Vec<f64> = days.iter().map(|d| noise.normal(0.5) + if *d > date(2021, 6, 29) { 0.3 } else { 0.0 }).collect();
            for chain in 0..5 {
                for copy in 0..2 {
                    let store = looks.stores.len() as u32;
                    looks.stores.push(format!("{cell}-{chain}-{copy}"));
                    let level = -17.0 + noise.normal(2.0);
                    for (day, wx) in days.iter().zip(&weather) {
                        for kind in [Kind::Lot, Kind::Roof] {
                            let mut row = Look { store, cell, chain, kind, orbit: 1, day: *day, quarter: retail_quarter(*day), closed: holiday(*day).is_some(), db: level + wx + noise.normal(0.48) };
                            if store == 6 && *day < date(2021, 1, 1) {
                                row.db -= 4.0;
                            }
                            if kind == Kind::Lot {
                                row.db += signal[&(chain, row.quarter)];
                                let early = row.weekday() == 6 || (row.weekday() == 5 && *day < date(2021, 7, 1));
                                if chain == COSTCO && early {
                                    row.db -= 0.9;
                                }
                            }
                            looks.rows.push(row);
                        }
                    }
                }
            }
        }
        (looks, signal)
    }

    #[test]
    fn finds_a_planted_signal_with_honest_margins() {
        let (looks, signal) = planted(&mut Noise(7));
        assert_eq!(looks.rebuilt(), HashSet::from([6]), "only the store built in 2021");
        let index = estimates(&changes(&looks.clean(), Kind::Lot, 4, |r| r.quarter));
        assert_eq!(index.len(), 40);
        let centred = |chain: usize, q: i32| signal[&(chain, q)] - (0..5).map(|c| signal[&(c, q)]).sum::<f64>() / 5.0;
        let truth: Vec<f64> = index.keys().map(|&(c, q)| centred(c, q) - centred(c, q - 4)).collect();
        let found: Vec<f64> = index.values().map(|e| e.mean).collect();
        assert!(correlation(&truth, &found) > 0.97);
        let errors: Vec<f64> = index.values().zip(&truth).map(|(e, t)| (e.mean - t) / e.se).collect();
        let spread = variance(&errors).sqrt();
        assert!((0.6..1.6).contains(&spread), "margins of error are wrong: {spread}");
    }

    #[test]
    fn roofs_show_no_signal() {
        let (looks, _) = planted(&mut Noise(8));
        let index = estimates(&changes(&looks.clean(), Kind::Roof, 4, |r| r.quarter));
        let z: Vec<f64> = index.values().map(|e| e.mean / e.se).collect();
        assert!(variance(&z).sqrt() < 1.6);
    }

    #[test]
    fn early_closing_would_fool_the_index_without_the_rule() {
        let (looks, signal) = planted(&mut Noise(9));
        let miss = |l: &Looks| {
            let index = estimates(&changes(l, Kind::Lot, 4, |r| r.quarter));
            let centred = |q: i32| signal[&(COSTCO, q)] - (0..5).map(|c| signal[&(c, q)]).sum::<f64>() / 5.0;
            index.iter().filter(|((c, _), _)| *c == COSTCO).map(|((_, q), e)| (e.mean - centred(*q) + centred(q - 4)).abs()).sum::<f64>()
        };
        assert!(miss(&looks.clean()) < 0.7 * miss(&looks));
    }
}
