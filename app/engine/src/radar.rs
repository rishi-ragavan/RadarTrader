//! Reads Sentinel-1 radar brightness inside outlines, through Microsoft's free Planetary Computer.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use crate::geo::{area, contains, Ring};
use crate::http;

const API: &str = "https://planetarycomputer.microsoft.com/api";
const COLLECTION: &str = "sentinel-1-rtc";
/// The service accepts at most this many outlines at once.
const BATCH: usize = 32;
/// Share of an outline that must hold usable pixels.
const MIN_VALID: f64 = 0.95;

#[derive(Clone, Debug)]
pub struct Scene {
    pub id: String,
    pub taken: String,
    pub orbit: i64,
    pub platform: String,
    footprint: Vec<Ring>,
}

impl Scene {
    pub fn covers(&self, lon: f64, lat: f64) -> bool {
        self.footprint.iter().any(|ring| contains(ring, lon, lat))
    }
}

/// Brightness in decibels.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub median: f64,
    pub mean: f64,
    pub pixels: f64,
}

/// Evening passes over any of the points between two dates (YYYY-MM-DD).
pub fn search(points: &[[f64; 2]], start: &str, end: &str, tries: u32) -> Result<Vec<Scene>> {
    let mut body = json!({
        "collections": [COLLECTION],
        "datetime": format!("{start}T00:00:00Z/{end}T23:59:59Z"),
        "limit": 250,
        "query": { "sat:orbit_state": { "eq": "ascending" } },
        "intersects": { "type": "MultiPoint", "coordinates": points },
    });
    let mut scenes = vec![];
    loop {
        let page = http::post(&format!("{API}/stac/v1/search"), &body, tries)?;
        let found = page["features"].as_array().context("the image search changed its answer format")?;
        for item in found {
            scenes.push(scene(item)?);
        }
        let next = page["links"].as_array().and_then(|links| links.iter().find(|l| l["rel"] == "next"));
        match next.and_then(|l| l["body"].as_object()) {
            Some(more) if !found.is_empty() => body.as_object_mut().unwrap().extend(more.clone()),
            _ => return Ok(scenes),
        }
    }
}

fn scene(item: &Value) -> Result<Scene> {
    let p = &item["properties"];
    let text = |v: &Value| v.as_str().map(str::to_string).context("an image is missing its details");
    let shape = &item["geometry"]["coordinates"];
    let ring = |v: &Value| serde_json::from_value::<Ring>(v[0].clone());
    let footprint = if item["geometry"]["type"] == "Polygon" { vec![ring(shape)?] } else { shape.as_array().context("an image has no footprint")?.iter().map(ring).collect::<Result<_, _>>()? };
    Ok(Scene { id: text(&item["id"])?, taken: text(&p["datetime"])?, orbit: p["sat:relative_orbit"].as_i64().unwrap_or(0), platform: text(&p["platform"])?, footprint })
}

/// One reading per outline; `None` where the image does not cover it properly.
pub fn read(scene: &str, outlines: &[&Ring], tries: u32) -> Result<Vec<Option<Reading>>> {
    let mut out = vec![];
    for batch in outlines.chunks(BATCH) {
        let features: Vec<Value> = batch.iter().map(|ring| json!({ "type": "Feature", "properties": {}, "geometry": { "type": "Polygon", "coordinates": [ring] } })).collect();
        let answer = http::post(&format!("{API}/data/v1/item/statistics?collection={COLLECTION}&item={scene}&assets=vh"), &json!({ "type": "FeatureCollection", "features": features }), tries)?;
        let answers = answer["features"].as_array().context("the reading service changed its answer format")?;
        if answers.len() != batch.len() {
            bail!("the service returned {} outlines instead of {}", answers.len(), batch.len());
        }
        for (ring, feature) in batch.iter().zip(answers) {
            let stats = feature["properties"]["statistics"].as_object().and_then(|s| s.values().next()).context("a reading is missing")?;
            let number = |key: &str| stats[key].as_f64().unwrap_or(0.0);
            // The service's own percentage describes the bounding box, so compare with the outline's area
            // (a pixel is 10 m by 10 m).
            let enough = number("valid_pixels") >= MIN_VALID * area(ring) / 100.0;
            let decibels = |v: f64| 10.0 * v.log10();
            out.push((enough && number("median") > 0.0).then(|| Reading { median: decibels(number("median")), mean: decibels(number("mean")), pixels: number("valid_pixels") }));
        }
    }
    Ok(out)
}
