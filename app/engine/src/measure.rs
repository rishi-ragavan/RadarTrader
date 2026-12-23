//! Measures any parking lot on request: finds its outline on OpenStreetMap, reads a year of evening
//! radar passes, and says how the latest evenings compare with that lot's own normal.

use std::collections::HashMap;
use std::sync::{atomic::AtomicUsize, atomic::Ordering, mpsc};
use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::geo::{area, centre, distance, Ring};
use crate::http;
use crate::looks::{holiday, median};
use crate::radar;
use crate::refresh::{app_db, now};

/// Smaller lots hold too few 10 m pixels to read.
const SMALLEST_M2: f64 = 1_500.0;
/// Stops a slip of the mouse from asking for an airport.
const LARGEST_M2: f64 = 400_000.0;
const NEAR_M: f64 = 60.0;
const MOST_LOTS: i64 = 50;
const DAYS: i64 = 365;
const THREADS: usize = 4;

/// One evening is noisy. On the project's own stores since mid-2024, this cut caught 62% of evenings
/// when a store was closed and wrongly flagged about 5% of ordinary ones.
pub const QUIET_DB: f64 = -1.25;
/// Reached by about 6% of ordinary evenings.
pub const BUSY_DB: f64 = 1.0;
/// Passes on one orbit needed before "normal" means anything.
const FEWEST: usize = 5;

struct Found {
    name: Option<String>,
    lot: Ring,
    roof: Option<Ring>,
}

/// The parking lot at a point, or the nearest within 60 m, plus the largest building beside it.
fn find(lon: f64, lat: f64) -> AppResult<Found> {
    let query = format!(
        "[out:json][timeout:25];(way(around:{NEAR_M},{lat},{lon})[\"amenity\"=\"parking\"];relation(around:{NEAR_M},{lat},{lon})[\"amenity\"=\"parking\"];way(around:250,{lat},{lon})[\"building\"];);out tags geom 400;"
    );
    let answer = http::post_form("https://overpass-api.de/api/interpreter", "data", &query, 3).map_err(|e| AppError::new(503, format!("the map service is busy, try again in a minute ({e})")))?;
    choose(&answer, lon, lat)
}

fn choose(answer: &Value, lon: f64, lat: f64) -> AppResult<Found> {
    let ring = |points: &Value| -> Option<Ring> {
        let ring: Ring = points.as_array()?.iter().filter_map(|p| Some([p["lon"].as_f64()?, p["lat"].as_f64()?])).collect();
        (ring.len() > 3 && ring.first() == ring.last()).then_some(ring)
    };
    let (mut lots, mut buildings) = (vec![], vec![]);
    for item in answer["elements"].as_array().into_iter().flatten() {
        let tags = &item["tags"];
        let mut shapes: Vec<Ring> = ring(&item["geometry"]).into_iter().collect();
        for part in item["members"].as_array().into_iter().flatten().filter(|m| m["role"] == "outer") {
            shapes.extend(ring(&part["geometry"]));
        }
        let name = tags["name"].as_str().map(str::to_string);
        let garage = matches!(tags["parking"].as_str(), Some("multi-storey" | "underground"));
        for shape in shapes {
            if tags["amenity"] == "parking" && !garage {
                lots.push((name.clone(), shape));
            } else if !tags["building"].is_null() {
                buildings.push((name.clone(), shape));
            }
        }
    }
    let (own_name, lot) = lots
        .into_iter()
        .filter(|(_, ring)| area(ring) >= SMALLEST_M2 && distance(ring, lon, lat) <= NEAR_M)
        // A lot under the pointer wins; otherwise the nearest one.
        .min_by(|a, b| distance(&a.1, lon, lat).total_cmp(&distance(&b.1, lon, lat)).then(area(&b.1).total_cmp(&area(&a.1))))
        .ok_or_else(|| AppError::new(422, "There is no parking lot of a useful size mapped there. Zoom in and click on the paved area itself."))?;
    if area(&lot) > LARGEST_M2 {
        return Err(AppError::new(422, "That parking area is too large to measure as one lot."));
    }
    let beside = |b: &Ring| {
        let [x, y] = centre(b);
        b.iter().map(|p| distance(&lot, p[0], p[1])).fold(distance(&lot, x, y), f64::min) <= NEAR_M
    };
    let building = buildings.into_iter().filter(|(_, b)| area(b) >= 500.0 && beside(b)).max_by(|a, b| area(&a.1).total_cmp(&area(&b.1)));
    let (building_name, roof) = building.map_or((None, None), |(name, ring)| (name, Some(ring)));
    Ok(Found { name: own_name.or(building_name), lot, roof })
}

/// Queues a lot and returns its id. Asking for the same lot again returns the existing one.
pub fn add(app: &str, lon: f64, lat: f64, name: Option<String>) -> AppResult<i64> {
    let db = app_db(app)?;
    let mut query = db.prepare("SELECT id, outline FROM lot")?;
    let known: Vec<(i64, String)> = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    for (id, outline) in &known {
        if distance(&serde_json::from_str(outline)?, lon, lat) == 0.0 {
            return Ok(*id);
        }
    }
    if known.len() as i64 >= MOST_LOTS {
        return Err(AppError::new(409, format!("You are already watching {MOST_LOTS} lots. Remove one first.")));
    }
    let found = find(lon, lat)?;
    let name = name.filter(|n| !n.trim().is_empty()).or(found.name).unwrap_or_else(|| "Parking lot".into());
    let [x, y] = centre(&found.lot);
    let outline = serde_json::to_string(&found.lot)?;
    if let Some((id, _)) = known.iter().find(|(_, o)| *o == outline) {
        return Ok(*id);
    }
    db.execute(
        "INSERT INTO lot (name, lat, lon, lotM2, outline, roof, status, progress, total, createdAt) VALUES (?1,?2,?3,?4,?5,?6,'queued',0,0,?7)",
        params![name.trim(), y, x, area(&found.lot).round() as i64, outline, found.roof.map(|r| serde_json::to_string(&r)).transpose()?, now()],
    )?;
    Ok(db.last_insert_rowid())
}

pub fn remove(app: &str, id: i64) -> AppResult<()> {
    match app_db(app)?.execute("DELETE FROM lot WHERE id=?1", [id])? {
        0 => Err(AppError::missing("That lot")),
        _ => Ok(()),
    }
}

/// Reads every pass of the last year that this lot does not have yet.
fn measure(db: &mut Connection, id: i64) -> AppResult<()> {
    let (lon, lat, outline, roof): (f64, f64, String, Option<String>) = db.query_row("SELECT lon, lat, outline, roof FROM lot WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    let lot: Ring = serde_json::from_str(&outline)?;
    let roof: Option<Ring> = roof.map(|r| serde_json::from_str(&r)).transpose()?;
    let have: Vec<String> = db.prepare("SELECT sceneId FROM lot_reading WHERE lotId=?1")?.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let today = Utc::now().date_naive();
    let scenes: Vec<_> = radar::search(&[[lon, lat]], &(today - chrono::Duration::days(DAYS)).to_string(), &today.to_string(), 4)?.into_iter().filter(|s| !have.contains(&s.id)).collect();
    db.execute("UPDATE lot SET status='reading', progress=0, total=?2, error=NULL WHERE id=?1", params![id, scenes.len() as i64])?;

    let (next, (send, receive)) = (AtomicUsize::new(0), mpsc::channel());
    let mut failed = 0;
    std::thread::scope(|scope| -> AppResult<()> {
        for _ in 0..THREADS {
            let (send, next, scenes, lot, roof) = (send.clone(), &next, &scenes, &lot, &roof);
            scope.spawn(move || {
                let outlines: Vec<&Ring> = std::iter::once(lot).chain(roof).collect();
                while let Some(scene) = scenes.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if send.send((scene, radar::read(&scene.id, &outlines, 4))).is_err() {
                        return;
                    }
                }
            });
        }
        drop(send);
        for (scene, readings) in receive {
            match readings {
                Ok(r) => {
                    if let Some(Some(lot)) = r.first() {
                        db.execute(
                            "INSERT OR IGNORE INTO lot_reading VALUES (?1,?2,?3,?4,?5,?6)",
                            params![id, scene.id, scene.taken, scene.orbit, lot.median, r.get(1).copied().flatten().map(|r| r.median)],
                        )?;
                    }
                }
                Err(_) => failed += 1,
            }
            // Nothing to update means the lot was removed while we were reading it.
            if db.execute("UPDATE lot SET progress=progress+1 WHERE id=?1", [id])? == 0 {
                return Ok(());
            }
        }
        Ok(())
    })?;
    if failed > 0 && failed * 2 > scenes.len() {
        return Err(AppError::new(503, "The radar service failed on most images. It will be tried again."));
    }
    db.execute("UPDATE lot SET status='ready', refreshedAt=?2 WHERE id=?1", params![id, now()])?;
    Ok(())
}

/// Works through the queue for as long as the app runs, and re-reads each lot once a day.
pub fn start_worker(app: String) {
    std::thread::spawn(move || {
        let mut db = loop {
            match app_db(&app) {
                Ok(db) => break db,
                Err(e) => eprintln!("lot worker: {e}"),
            }
            std::thread::sleep(Duration::from_secs(10));
        };
        // Anything half-read when the app last stopped goes back in the queue; saved passes are kept.
        let _ = db.execute("UPDATE lot SET status='queued' WHERE status='reading'", []);
        loop {
            let day_ago = (Utc::now() - chrono::Duration::days(1)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
            let job: Option<i64> = db
                .query_row("SELECT id FROM lot WHERE status='queued' OR (status='ready' AND refreshedAt<?1) ORDER BY status='ready', id LIMIT 1", [day_ago], |r| r.get(0))
                .optional()
                .unwrap_or(None);
            let Some(id) = job else {
                std::thread::sleep(Duration::from_millis(700));
                continue;
            };
            if let Err(e) = measure(&mut db, id) {
                eprintln!("lot {id}: {e}");
                let _ = db.execute("UPDATE lot SET status='failed', error=?2 WHERE id=?1", params![id, e.message]);
            }
        }
    });
}

pub fn retry(app: &str, id: i64) -> AppResult<()> {
    match app_db(app)?.execute("UPDATE lot SET status='queued', error=NULL WHERE id=?1 AND status IN ('ready','failed')", [id])? {
        0 => Err(AppError::new(409, "That lot is already being read, or does not exist.")),
        _ => Ok(()),
    }
}

#[derive(Serialize)]
pub struct LotView {
    pub id: i64,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub lot_m2: i64,
    pub outline: Value,
    pub roof: Option<Value>,
    pub status: String,
    pub progress: i64,
    pub total: i64,
    pub error: Option<String>,
    pub refreshed_at: Option<String>,
    pub evenings: Vec<Evening>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Evening {
    pub taken: String,
    /// Against this lot's own normal on the same orbit.
    pub db: f64,
    /// The building beside it, as a check on weather and the satellite.
    pub roof_db: Option<f64>,
    pub label: &'static str,
    pub holiday: Option<&'static str>,
}

/// Compares every reading with the middle reading of its orbit, because brightness depends on the angle.
pub fn evenings(lon: f64, readings: &[(String, i64, f64, Option<f64>)]) -> Vec<Evening> {
    let mut lots: HashMap<i64, Vec<f64>> = HashMap::new();
    let mut roofs: HashMap<i64, Vec<f64>> = HashMap::new();
    for (_, orbit, lot, roof) in readings {
        lots.entry(*orbit).or_default().push(*lot);
        roofs.entry(*orbit).or_default().extend(roof);
    }
    let normal: HashMap<i64, f64> = lots.into_iter().filter(|(_, v)| v.len() >= FEWEST).map(|(o, mut v)| (o, median(&mut v))).collect();
    let roof_normal: HashMap<i64, f64> = roofs.into_iter().filter(|(_, v)| v.len() >= FEWEST).map(|(o, mut v)| (o, median(&mut v))).collect();
    let mut out: Vec<Evening> = readings
        .iter()
        .filter_map(|(taken, orbit, lot, roof)| {
            let db = lot - normal.get(orbit)?;
            let label = if db <= QUIET_DB { "quieter" } else if db >= BUSY_DB { "busier" } else { "usual" };
            let day = DateTime::parse_from_rfc3339(taken).map(|t| t.naive_utc()).or_else(|_| NaiveDateTime::parse_from_str(taken, "%Y-%m-%d %H:%M:%S")).ok()?;
            let local = (day + chrono::Duration::seconds((lon / 15.0 * 3600.0) as i64)).date();
            Some(Evening { taken: taken.clone(), db, roof_db: roof.zip(roof_normal.get(orbit)).map(|(r, n)| r - n), label, holiday: holiday(local) })
        })
        .collect();
    out.sort_by(|a, b| a.taken.cmp(&b.taken));
    out
}

pub fn list(app: &str, only: Option<i64>) -> AppResult<Vec<LotView>> {
    let db = app_db(app)?;
    let mut query = db.prepare("SELECT id, name, lat, lon, lotM2, outline, roof, status, progress, total, error, refreshedAt FROM lot WHERE ?1 IS NULL OR id=?1 ORDER BY id DESC")?;
    let mut lots: Vec<LotView> = query
        .query_map([only], |r| {
            let shape = |v: Option<String>| v.and_then(|s| serde_json::from_str(&s).ok());
            Ok(LotView {
                id: r.get(0)?,
                name: r.get(1)?,
                lat: r.get(2)?,
                lon: r.get(3)?,
                lot_m2: r.get(4)?,
                outline: shape(r.get(5)?).unwrap_or(Value::Null),
                roof: shape(r.get(6)?),
                status: r.get(7)?,
                progress: r.get(8)?,
                total: r.get(9)?,
                error: r.get(10)?,
                refreshed_at: r.get(11)?,
                evenings: vec![],
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut query = db.prepare("SELECT takenAt, orbit, lotDb, roofDb FROM lot_reading WHERE lotId=?1")?;
    for lot in &mut lots {
        let readings: Vec<_> = query.query_map([lot.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
        lot.evenings = evenings(lot.lon, &readings);
    }
    Ok(lots)
}

pub fn one(app: &str, id: i64) -> AppResult<LotView> {
    list(app, Some(id))?.pop().ok_or_else(|| AppError::missing("That lot"))
}

#[derive(Serialize)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// Turns an address or shop name into map positions.
pub fn places(text: &str) -> AppResult<Vec<Place>> {
    let url = format!("https://nominatim.openstreetmap.org/search?format=json&limit=5&countrycodes=us&q={}", http::encode(text));
    let found = http::get(&url, 2).map_err(|e| AppError::new(503, format!("the address search is busy ({e})")))?;
    let number = |v: &Value| v.as_str().and_then(|s| s.parse().ok());
    Ok(found.as_array().into_iter().flatten().filter_map(|p| Some(Place { name: p["display_name"].as_str()?.to_string(), lat: number(&p["lat"])?, lon: number(&p["lon"])? })).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn square(west: f64, south: f64, size: f64) -> Value {
        let p = |x: f64, y: f64| json!({ "lon": west + x * size, "lat": south + y * size });
        json!([p(0., 0.), p(1., 0.), p(1., 1.), p(0., 1.), p(0., 0.)])
    }

    #[test]
    fn picks_the_lot_under_the_pointer_and_the_building_beside_it() {
        let answer = json!({ "elements": [
            { "tags": { "amenity": "parking" }, "geometry": square(0.002, 0.0, 0.001) },
            { "tags": { "amenity": "parking" }, "geometry": square(0.0, 0.0, 0.001) },
            { "tags": { "amenity": "parking", "parking": "multi-storey" }, "geometry": square(0.0, 0.0, 0.001) },
            { "tags": { "building": "retail", "name": "Shop" }, "geometry": square(0.0, 0.0011, 0.0008) },
            { "tags": { "building": "retail", "name": "Far away" }, "geometry": square(0.0, 0.01, 0.002) },
        ] });
        let found = choose(&answer, 0.0005, 0.0005).unwrap();
        assert_eq!(found.lot[0], [0.0, 0.0]);
        assert_eq!(found.name.as_deref(), Some("Shop"));
        assert!(found.roof.is_some());
        assert_eq!(choose(&json!({ "elements": [] }), 0.0, 0.0).err().unwrap().status, 422);
    }

    #[test]
    fn labels_evenings_against_the_same_orbit() {
        let mut readings: Vec<_> = (1..=9).map(|d| (format!("2025-10-0{d}T23:30:00Z"), 1, -15.0, Some(-10.0))).collect();
        readings.extend((1..=6).map(|d| (format!("2025-11-0{d}T23:30:00Z"), 2, -12.0, None)));
        readings.push(("2025-12-25T23:30:00Z".into(), 1, -17.0, Some(-10.1)));
        readings.push(("2025-12-26T23:30:00Z".into(), 2, -10.5, None));
        readings.push(("2025-12-27T23:30:00Z".into(), 3, -10.5, None));
        let out = evenings(-86.0, &readings);
        assert_eq!(out.len(), 17, "an orbit with one pass has no normal to compare with");
        let last = &out[15..];
        assert_eq!((last[0].label, last[0].holiday), ("quieter", Some("Christmas")));
        assert_eq!((last[1].label, last[1].holiday), ("busier", None));
        assert!(out[..15].iter().all(|e| e.label == "usual"));
    }
}
