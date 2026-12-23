"""End to end through HTTP: FastAPI, the Rust engine and a fresh database made by the Prisma migration. No internet needed."""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import pytest

HERE = Path(__file__).parent.parent
DB = os.path.join(tempfile.mkdtemp(), "test.db")
os.environ["PARKING_DB"] = DB

from fastapi.testclient import TestClient  # noqa: E402

from api.main import app  # noqa: E402

QUARTER = 2026 * 4 + 2
RING = [[-86.0, 40.0], [-85.999, 40.0], [-85.999, 40.001], [-86.0, 40.001], [-86.0, 40.0]]


def write(*steps):
    """Runs SQL in another process: two copies of SQLite must not open one file inside the same process."""
    code = "import json,sqlite3,sys; db=sqlite3.connect(sys.argv[1],timeout=20); [db.execute(q,v) for q,v in json.load(sys.stdin)]; db.commit()"
    return subprocess.run([sys.executable, "-c", code, DB], input=json.dumps(steps), text=True, capture_output=True)


def fill(passed: bool):
    steps = [(f"DELETE FROM {table}", []) for table in ("snapshot", "chain_quarter", "store", "practice_order", "lot")]
    checks = {"areas": 25, "saturday": {"db": 0.1, "se": 0.01, "pass": passed}, "drift": {"roof_sd": 0.02, "lot_sd": 0.09, "split_lot": 0.6, "split_roof": 0.1, "pass": passed}}
    evidence = {"holidays": [], "week": [], "costco": [], "months": []}
    steps.append(("INSERT INTO snapshot VALUES (1,'2026-12-23T00:00:00Z',10,25,60,1,0,'2026-12-22',?,?)", [json.dumps(checks), json.dumps(evidence)]))
    for chain, change in (("Costco", 0.2), ("Walmart", 0.01), ("HomeDepot", -0.2)):
        steps.append(("INSERT INTO chain_quarter VALUES (?,?,?,0.05,0.0,0.05,20)", [chain, QUARTER, change]))
    steps.append(("INSERT INTO store VALUES ('way/1','Costco','Testville',40,-86,9000,?,?,0,?,?)", [json.dumps(RING), json.dumps(RING), json.dumps({"lot": [100, None], "roof": [0, 5]}), json.dumps([["2025-12-25", -200]])]))
    done = write(*steps)
    assert done.returncode == 0, done.stderr


@pytest.fixture(scope="module")
def web():
    for migration in sorted((HERE / "prisma" / "migrations").glob("*/migration.sql")):
        subprocess.run([sys.executable, "-c", "import sqlite3,sys; sqlite3.connect(sys.argv[1]).executescript(sys.stdin.read())", DB], input=migration.read_text(), text=True, check=True)
    with TestClient(app) as client:
        yield client


def test_results(web):
    fill(passed=False)
    assert web.get("/api/overview").json()["blocked"] is True
    assert web.get("/api/chains").json()[0]["label"] == "Aug–Oct 2026"
    store = web.get("/api/stores/way/1").json()
    assert store["monthly"]["lot"] == [1.0, None] and store["holidays"] == [{"day": "2025-12-25", "db": -2.0}]
    assert web.get("/api/stores/way/2").status_code == 404
    assert web.get("/api/nothing").status_code == 404


def test_orders_are_held_back_until_the_checks_pass(web):
    fill(passed=False)
    refused = web.post("/api/orders", json={"chain": "Costco"})
    assert refused.status_code == 409 and "safety checks" in refused.json()["detail"]
    fill(passed=True)
    assert web.get("/api/desk").json()["blocked"] is False
    assert {p["chain"]: p["side"] for p in web.get("/api/desk").json()["proposals"]} == {"Costco": "buy", "Walmart": "none", "HomeDepot": "short"}
    assert {p["chain"]: p["side"] for p in web.get("/api/desk?rule=reverse").json()["proposals"]} == {"Costco": "short", "Walmart": "none", "HomeDepot": "buy"}
    assert web.post("/api/orders", json={"chain": "Walmart"}).status_code == 409, "too close to call"


def test_bad_requests_never_reach_the_engine(web):
    assert web.post("/api/orders", json={"chain": "Kroger"}).status_code == 422
    assert web.get("/api/desk?rule=guess").status_code == 422
    assert web.post("/api/lots", json={"lat": 51.5, "lon": -0.1}).status_code == 422, "outside the US"
    assert web.get("/api/places?q=a").status_code == 422
    assert web.delete("/api/lots/99").status_code == 404
    assert web.post("/api/orders/99/close").status_code == 404


def test_the_same_order_cannot_be_stored_twice(web):
    fill(passed=True)
    row = ["INSERT INTO practice_order (key,chain,ticker,quarter,rule,side,amount,overridden,price,placedAt) VALUES ('Costco-1-follow','Costco','COST',1,'follow','buy',1000,0,100,'2026-12-23T00:00:00Z')", []]
    assert write(row).returncode == 0
    assert "UNIQUE constraint" in write(row).stderr


def test_pages_cannot_leak_files(web):
    for path in ("/..%2f..%2fapi/main.py", "/%2e%2e/%2e%2e/package.json", "/../app.db"):
        assert "parking_core" not in web.get(path).text and "prisma" not in web.get(path).text
