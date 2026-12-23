//! What the pages ask for, straight from the app's database.

use rusqlite::OptionalExtension;
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};
use crate::practice::ticker;
use crate::refresh::app_db;

/// "Aug–Oct 2026"
pub fn quarter_label(q: i32) -> String {
    let (year, part) = (q.div_euclid(4), q.rem_euclid(4));
    match part {
        0 => format!("Feb–Apr {year}"),
        1 => format!("May–Jul {year}"),
        2 => format!("Aug–Oct {year}"),
        _ => format!("Nov {year}–Jan {}", year + 1),
    }
}

pub fn overview(app: &str) -> AppResult<Value> {
    let db = app_db(app)?;
    let row = db
        .query_row("SELECT builtAt, readings, areas, areasTotal, stores, leftOut, lastPass, gates FROM snapshot ORDER BY id DESC LIMIT 1", [], |r| {
            Ok((json!({ "built_at": r.get::<_, String>(0)?, "readings": r.get::<_, i64>(1)?, "areas": r.get::<_, i64>(2)?, "areas_total": r.get::<_, i64>(3)?, "stores": r.get::<_, i64>(4)?, "left_out": r.get::<_, i64>(5)?, "last_pass": r.get::<_, String>(6)? }), r.get::<_, String>(7)?))
        })
        .optional()?;
    let (mut view, gates) = row.ok_or_else(|| AppError::new(503, "Nothing has been built yet. Run: parking refresh"))?;
    let gates: Value = serde_json::from_str(&gates)?;
    view["blocked"] = json!(!(gates["saturday"]["pass"] == true && gates["drift"]["pass"] == true));
    view["checks"] = gates;
    Ok(view)
}

pub fn chains(app: &str) -> AppResult<Value> {
    let db = app_db(app)?;
    let mut query = db.prepare("SELECT chain, quarter, lot, lotSe, roof, roofSe, areas FROM chain_quarter ORDER BY quarter, chain")?;
    let rows = query.query_map([], |r| {
        let (chain, quarter): (String, i32) = (r.get(0)?, r.get(1)?);
        Ok(json!({ "ticker": ticker(&chain), "chain": chain, "quarter": quarter, "label": quarter_label(quarter), "lot": r.get::<_, f64>(2)?, "lot_se": r.get::<_, f64>(3)?, "roof": r.get::<_, Option<f64>>(4)?, "roof_se": r.get::<_, Option<f64>>(5)?, "areas": r.get::<_, i64>(6)? }))
    })?;
    Ok(Value::Array(rows.collect::<Result<_, _>>()?))
}

pub fn stores(app: &str) -> AppResult<Value> {
    let db = app_db(app)?;
    let mut query = db.prepare("SELECT id, chain, area, lat, lon FROM store ORDER BY area, chain, id")?;
    let rows = query.query_map([], |r| Ok(json!({ "id": r.get::<_, String>(0)?, "chain": r.get::<_, String>(1)?, "area": r.get::<_, String>(2)?, "lat": r.get::<_, f64>(3)?, "lon": r.get::<_, f64>(4)? })))?;
    Ok(Value::Array(rows.collect::<Result<_, _>>()?))
}

pub fn store(app: &str, id: &str) -> AppResult<Value> {
    let db = app_db(app)?;
    let mut view = db
        .query_row("SELECT id, chain, area, lat, lon, lotM2, excluded, lot, roof, monthly, holidays FROM store WHERE id=?1", [id], |r| {
            let parsed = |i: usize| -> rusqlite::Result<Value> { Ok(serde_json::from_str(&r.get::<_, String>(i)?).unwrap_or(Value::Null)) };
            Ok(json!({ "id": r.get::<_, String>(0)?, "chain": r.get::<_, String>(1)?, "area": r.get::<_, String>(2)?, "lat": r.get::<_, f64>(3)?, "lon": r.get::<_, f64>(4)?, "lot_m2": r.get::<_, i64>(5)?, "excluded": r.get::<_, bool>(6)?,
                "outline": parsed(7)?, "roof": parsed(8)?, "monthly": parsed(9)?, "holidays": parsed(10)? }))
        })
        .optional()?
        .ok_or_else(|| AppError::missing("That store"))?;
    let to_db = |v: &Value| v.as_array().map(|a| a.iter().map(|x| x.as_f64().map(|n| n / 100.0)).collect::<Vec<_>>()).unwrap_or_default();
    let (lot, roof) = (to_db(&view["monthly"]["lot"]), to_db(&view["monthly"]["roof"]));
    view["monthly"] = json!({ "lot": lot, "roof": roof });
    let days: Vec<Value> = view["holidays"].as_array().into_iter().flatten().map(|h| json!({ "day": h[0], "db": h[1].as_f64().unwrap_or(0.0) / 100.0 })).collect();
    view["holidays"] = json!(days);
    Ok(view)
}

pub fn evidence(app: &str) -> AppResult<Value> {
    let text: Option<String> = app_db(app)?.query_row("SELECT evidence FROM snapshot ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).optional()?;
    let mut all: Value = serde_json::from_str(&text.ok_or_else(|| AppError::new(503, "Nothing has been built yet. Run: parking refresh"))?)?;
    all.as_object_mut().map(|o| o.remove("months"));
    Ok(all)
}
