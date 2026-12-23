//! Lets Python call the engine. Every function returns JSON text and releases Python's lock while Rust works.

use parking_engine::{error::AppResult, market, measure, practice, views};
use pyo3::{create_exception, exceptions::PyException, prelude::*};
use serde::Serialize;

create_exception!(parking_core, EngineError, PyException, "Raised with (status code, message).");

fn answer<T: Serialize + Send>(py: Python<'_>, work: impl FnOnce() -> AppResult<T> + Send) -> PyResult<String> {
    let result = py.detach(|| work().and_then(|value| Ok(serde_json::to_string(&value)?)));
    result.map_err(|e| EngineError::new_err((e.status, e.message)))
}

#[pyfunction]
fn overview(py: Python<'_>, db: &str) -> PyResult<String> {
    answer(py, || views::overview(db))
}
#[pyfunction]
fn chains(py: Python<'_>, db: &str) -> PyResult<String> {
    answer(py, || views::chains(db))
}
#[pyfunction]
fn stores(py: Python<'_>, db: &str) -> PyResult<String> {
    answer(py, || views::stores(db))
}
#[pyfunction]
fn store(py: Python<'_>, db: &str, id: &str) -> PyResult<String> {
    answer(py, || views::store(db, id))
}
#[pyfunction]
fn evidence(py: Python<'_>, db: &str) -> PyResult<String> {
    answer(py, || views::evidence(db))
}
#[pyfunction]
fn market_view(py: Python<'_>, db: &str) -> PyResult<String> {
    answer(py, || market::view(db))
}
#[pyfunction]
fn places(py: Python<'_>, text: &str) -> PyResult<String> {
    answer(py, || measure::places(text))
}
#[pyfunction]
fn lots(py: Python<'_>, db: &str) -> PyResult<String> {
    answer(py, || measure::list(db, None))
}
#[pyfunction]
fn lot(py: Python<'_>, db: &str, id: i64) -> PyResult<String> {
    answer(py, || measure::one(db, id))
}
#[pyfunction]
fn add_lot(py: Python<'_>, db: &str, lon: f64, lat: f64, name: Option<String>) -> PyResult<String> {
    answer(py, || measure::add(db, lon, lat, name).and_then(|id| measure::one(db, id)))
}
#[pyfunction]
fn retry_lot(py: Python<'_>, db: &str, id: i64) -> PyResult<String> {
    answer(py, || measure::retry(db, id).and_then(|_| measure::one(db, id)))
}
#[pyfunction]
fn remove_lot(py: Python<'_>, db: &str, id: i64) -> PyResult<String> {
    answer(py, || measure::remove(db, id))
}
#[pyfunction]
fn start_worker(db: String) {
    measure::start_worker(db);
}
#[pyfunction]
fn desk(py: Python<'_>, db: &str, rule: &str) -> PyResult<String> {
    answer(py, || practice::desk(db, rule))
}
#[pyfunction]
fn orders(py: Python<'_>, db: &str) -> PyResult<String> {
    answer(py, || practice::orders(db))
}
#[pyfunction]
fn place_order(py: Python<'_>, db: &str, chain: &str, rule: &str, override_checks: bool) -> PyResult<String> {
    answer(py, || practice::place(db, chain, rule, override_checks))
}
#[pyfunction]
fn close_order(py: Python<'_>, db: &str, id: i64) -> PyResult<String> {
    answer(py, || practice::close(db, id))
}
#[pyfunction]
fn remove_order(py: Python<'_>, db: &str, id: i64) -> PyResult<String> {
    answer(py, || practice::remove(db, id))
}

#[pymodule]
fn parking_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("EngineError", m.py().get_type::<EngineError>())?;
    m.add_function(wrap_pyfunction!(overview, m)?)?;
    m.add_function(wrap_pyfunction!(chains, m)?)?;
    m.add_function(wrap_pyfunction!(stores, m)?)?;
    m.add_function(wrap_pyfunction!(store, m)?)?;
    m.add_function(wrap_pyfunction!(evidence, m)?)?;
    m.add_function(wrap_pyfunction!(market_view, m)?)?;
    m.add_function(wrap_pyfunction!(places, m)?)?;
    m.add_function(wrap_pyfunction!(lots, m)?)?;
    m.add_function(wrap_pyfunction!(lot, m)?)?;
    m.add_function(wrap_pyfunction!(add_lot, m)?)?;
    m.add_function(wrap_pyfunction!(retry_lot, m)?)?;
    m.add_function(wrap_pyfunction!(remove_lot, m)?)?;
    m.add_function(wrap_pyfunction!(start_worker, m)?)?;
    m.add_function(wrap_pyfunction!(desk, m)?)?;
    m.add_function(wrap_pyfunction!(orders, m)?)?;
    m.add_function(wrap_pyfunction!(place_order, m)?)?;
    m.add_function(wrap_pyfunction!(close_order, m)?)?;
    m.add_function(wrap_pyfunction!(remove_order, m)?)?;
    Ok(())
}
