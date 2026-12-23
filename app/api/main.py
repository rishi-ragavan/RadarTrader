"""The web API. Rust does the work (engine/); this file checks what comes in, describes what goes out, and serves the pages.

Run from app/:  .venv/bin/uvicorn api.main:app"""
import os
from contextlib import asynccontextmanager
from pathlib import Path

import parking_core as core
from fastapi import FastAPI, Query, Request, Response
from fastapi.responses import FileResponse, JSONResponse
from pydantic import TypeAdapter

from . import models as m

HERE = Path(__file__).parent.parent
DB = os.environ.get("PARKING_DB", str(HERE / "app.db"))
PAGES = HERE / "web" / "dist"


@asynccontextmanager
async def lifespan(_: FastAPI):
    core.start_worker(DB)
    yield


app = FastAPI(title="RadarTrader", version="1.0", lifespan=lifespan, description="How busy parking lots look from free satellite radar.")


@app.exception_handler(core.EngineError)
def explain(_: Request, error: core.EngineError):
    status, message = error.args
    return JSONResponse({"detail": message}, status)


def read(kind, text: str):
    return TypeAdapter(kind).validate_json(text)


# Plain "def" endpoints run in worker threads, and Rust releases Python's lock, so a slow request never blocks the others.

@app.get("/api/overview", tags=["results"])
def overview() -> m.Overview:
    return read(m.Overview, core.overview(DB))


@app.get("/api/chains", tags=["results"])
def chains() -> list[m.ChainQuarter]:
    return read(list[m.ChainQuarter], core.chains(DB))


@app.get("/api/stores", tags=["results"])
def stores() -> list[m.StorePin]:
    return read(list[m.StorePin], core.stores(DB))


@app.get("/api/stores/{store_id:path}", tags=["results"])
def store(store_id: str) -> m.Store:
    return read(m.Store, core.store(DB, store_id))


@app.get("/api/evidence", tags=["results"])
def evidence() -> m.Evidence:
    return read(m.Evidence, core.evidence(DB))


@app.get("/api/market", tags=["results"])
def market() -> m.Market:
    return read(m.Market, core.market_view(DB))


@app.get("/api/places", tags=["measure any lot"])
def places(q: str = Query(min_length=3, max_length=120)) -> list[m.Place]:
    return read(list[m.Place], core.places(q))


@app.get("/api/lots", tags=["measure any lot"])
def lots() -> list[m.Lot]:
    return read(list[m.Lot], core.lots(DB))


@app.post("/api/lots", status_code=202, tags=["measure any lot"])
def add_lot(new: m.NewLot) -> m.Lot:
    """Finds the parking lot at a point and queues a year of radar passes. Poll the lot to follow progress."""
    return read(m.Lot, core.add_lot(DB, new.lon, new.lat, new.name))


@app.get("/api/lots/{lot_id}", tags=["measure any lot"])
def lot(lot_id: int) -> m.Lot:
    return read(m.Lot, core.lot(DB, lot_id))


@app.post("/api/lots/{lot_id}/refresh", status_code=202, tags=["measure any lot"])
def refresh_lot(lot_id: int) -> m.Lot:
    return read(m.Lot, core.retry_lot(DB, lot_id))


@app.delete("/api/lots/{lot_id}", status_code=204, tags=["measure any lot"])
def remove_lot(lot_id: int) -> Response:
    core.remove_lot(DB, lot_id)
    return Response(status_code=204)


@app.get("/api/desk", tags=["practice"])
def desk(rule: m.Rule = "follow") -> m.Desk:
    """What the rule says about the last finished quarter, and whether the safety checks allow it."""
    return read(m.Desk, core.desk(DB, rule))


@app.get("/api/orders", tags=["practice"])
def orders() -> list[m.Order]:
    return read(list[m.Order], core.orders(DB))


@app.post("/api/orders", status_code=201, tags=["practice"])
def place_order(new: m.NewOrder) -> list[m.Order]:
    core.place_order(DB, new.chain, new.rule, new.override)
    return orders()


@app.post("/api/orders/{order_id}/close", tags=["practice"])
def close_order(order_id: int) -> list[m.Order]:
    core.close_order(DB, order_id)
    return orders()


@app.delete("/api/orders/{order_id}", tags=["practice"])
def remove_order(order_id: int) -> list[m.Order]:
    core.remove_order(DB, order_id)
    return orders()


@app.get("/{path:path}", include_in_schema=False)
def pages(path: str) -> Response:
    """The built front end. Unknown addresses get the main page, which shows the right view."""
    if path.startswith("api/"):
        return JSONResponse({"detail": "There is nothing at this address."}, 404)
    file = (PAGES / path).resolve()
    if file.is_file() and file.is_relative_to(PAGES.resolve()):
        return FileResponse(file)
    if Path(path).suffix:
        return JSONResponse({"detail": "There is no such file."}, 404)
    if (PAGES / "index.html").is_file():
        return FileResponse(PAGES / "index.html")
    return JSONResponse({"detail": "The pages are not built yet. Run: npm run build"}, 503)
