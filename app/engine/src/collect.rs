//! Collects the radar history of the fixed stores. Safe to stop and rerun: an image is saved together
//! with its "done" marker, and finished images are skipped.

use std::collections::{BTreeMap, HashSet};
use std::sync::{atomic::AtomicUsize, atomic::Ordering, mpsc};

use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, Connection};

use crate::geo::Ring;
use crate::radar::{self, Reading, Scene};
use crate::refresh::{now, sites, Site};

const THREADS: usize = 4;
const SCHEMA: &str = "PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS looks(store TEXT, kind TEXT, scene TEXT, cell TEXT, chain TEXT, orbit INT, platform TEXT, sensed_at TEXT, fetched_at TEXT,
  vh_median REAL, vh_mean REAL, valid_px REAL, PRIMARY KEY(store, kind, scene)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS done(cell TEXT, scene TEXT, asked INT, kept INT, fetched_at TEXT, PRIMARY KEY(cell, scene));";

type Row<'a> = (&'a Site, &'static str, Reading);

pub fn read_scene<'a>(scene: &Scene, stores: &[&'a Site], tries: u32) -> Result<(usize, Vec<Row<'a>>)> {
    let wanted: Vec<(&Site, &'static str, &Ring)> = stores.iter().filter(|s| scene.covers(s.lon, s.lat)).flat_map(|s| [(*s, "lot", &s.lot), (*s, "roof", &s.roof)]).collect();
    let readings = radar::read(&scene.id, &wanted.iter().map(|w| w.2).collect::<Vec<_>>(), tries)?;
    let asked = wanted.len();
    Ok((asked, wanted.into_iter().zip(readings).filter_map(|((site, kind, _), r)| Some((site, kind, r?))).collect()))
}

/// Returns how many requests failed.
pub fn run(signal: &str, lots: &str, start: Option<String>) -> Result<usize> {
    let mut db = Connection::open(signal)?;
    db.busy_timeout(std::time::Duration::from_secs(30))?;
    db.execute_batch(SCHEMA)?;
    let today = Utc::now().date_naive();
    let start = start.unwrap_or_else(|| (today - chrono::Duration::days(45)).to_string());
    let done: HashSet<(String, String)> = db.prepare("SELECT cell, scene FROM done")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let sites = sites(lots)?;
    let mut areas: BTreeMap<&str, Vec<&Site>> = BTreeMap::new();
    for site in &sites {
        areas.entry(&site.cell).or_default().push(site);
    }
    let mut failed = 0;
    for (n, (cell, stores)) in areas.iter().enumerate() {
        let points: Vec<[f64; 2]> = stores.iter().map(|s| [s.lon, s.lat]).collect();
        let scenes: Vec<Scene> = match radar::search(&points, &start, &today.to_string(), 6) {
            Ok(found) => found.into_iter().filter(|s| !done.contains(&(cell.to_string(), s.id.clone()))).collect(),
            Err(e) => {
                println!("{cell}: could not list images: {e}");
                failed += 1;
                continue;
            }
        };
        let (next, (send, receive)) = (AtomicUsize::new(0), mpsc::channel());
        let (mut asked, mut kept) = (0, 0);
        std::thread::scope(|scope| -> Result<()> {
            for _ in 0..THREADS {
                let (send, next, scenes) = (send.clone(), &next, &scenes);
                scope.spawn(move || {
                    while let Some(scene) = scenes.get(next.fetch_add(1, Ordering::Relaxed)) {
                        if send.send((scene, read_scene(scene, stores, 6))).is_err() {
                            return;
                        }
                    }
                });
            }
            drop(send);
            for (scene, result) in receive {
                let (wanted, rows) = match result {
                    Ok(r) => r,
                    Err(e) => {
                        println!("{}: {e}", scene.id);
                        failed += 1;
                        continue;
                    }
                };
                let (tx, at) = (db.transaction()?, now());
                for (site, kind, r) in &rows {
                    tx.execute(
                        "INSERT OR REPLACE INTO looks VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                        params![site.store, kind, scene.id, site.cell, site.chain, scene.orbit, scene.platform, scene.taken, at, r.median, r.mean, r.pixels],
                    )?;
                }
                tx.execute("INSERT OR REPLACE INTO done VALUES(?1,?2,?3,?4,?5)", params![cell, scene.id, wanted as i64, rows.len() as i64, at])?;
                tx.commit()?;
                asked += wanted;
                kept += rows.len();
            }
            Ok(())
        })?;
        println!("{}/{} area {cell}: {} images, kept {kept} of {asked} readings", n + 1, areas.len(), scenes.len());
        if asked > 300 && kept * 2 < asked {
            bail!("over half the readings were rejected: a filter or the source has changed");
        }
    }
    Ok(failed)
}
