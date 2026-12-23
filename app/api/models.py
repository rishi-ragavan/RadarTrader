"""The shape of every answer. FastAPI turns these into the API description, and the front end's types are generated from it."""
from typing import Literal

from pydantic import BaseModel, Field

Chain = Literal["Walmart", "Target", "HomeDepot", "Lowes", "Costco"]
Rule = Literal["follow", "reverse"]
Ring = list[tuple[float, float]]


class Saturday(BaseModel):
    db: float
    se: float
    passed: bool = Field(alias="pass")


class Drift(BaseModel):
    roof_sd: float
    lot_sd: float
    split_lot: float
    split_roof: float
    passed: bool = Field(alias="pass")


class Checks(BaseModel):
    areas: int
    saturday: Saturday | None
    drift: Drift | None


class Overview(BaseModel):
    built_at: str
    readings: int
    areas: int
    areas_total: int
    stores: int
    left_out: int
    last_pass: str
    blocked: bool
    checks: Checks


class ChainQuarter(BaseModel):
    chain: Chain
    ticker: str
    quarter: int
    label: str
    lot: float
    lot_se: float
    roof: float | None
    roof_se: float | None
    areas: int


class StorePin(BaseModel):
    id: str
    chain: Chain
    area: str
    lat: float
    lon: float


class Monthly(BaseModel):
    lot: list[float | None]
    roof: list[float | None]


class HolidayEvening(BaseModel):
    day: str
    db: float


class Store(StorePin):
    lot_m2: int
    excluded: bool
    outline: Ring
    roof: Ring
    monthly: Monthly
    holidays: list[HolidayEvening]


class HolidayEffect(BaseModel):
    holiday: Literal["Christmas", "Thanksgiving", "Easter"]
    year: int
    chain: Chain
    kind: Literal["lot", "roof"]
    db: float
    looks: int
    lower: int


class Week(BaseModel):
    kind: Literal["lot", "roof"]
    chain: Chain
    days: list[float]


class CostcoYear(BaseModel):
    from_: int = Field(alias="from")
    saturday: float
    saturday_range: float
    sunday: float
    sunday_range: float


class Evidence(BaseModel):
    holidays: list[HolidayEffect]
    week: list[Week]
    costco: list[CostcoYear]


class Place(BaseModel):
    name: str
    lat: float
    lon: float


class NewLot(BaseModel):
    lat: float = Field(ge=24, le=50, description="Continental US")
    lon: float = Field(ge=-125, le=-66)
    name: str | None = Field(default=None, max_length=80)


class Evening(BaseModel):
    taken: str
    db: float
    roof_db: float | None
    label: Literal["quieter", "usual", "busier"]
    holiday: str | None


class Lot(BaseModel):
    id: int
    name: str
    lat: float
    lon: float
    lot_m2: int
    outline: Ring
    roof: Ring | None
    status: Literal["queued", "reading", "ready", "failed"]
    progress: int
    total: int
    error: str | None
    refreshed_at: str | None
    evenings: list[Evening]


class Points(BaseModel):
    mid: float
    low: float
    high: float


class MarketRow(BaseModel):
    chain: Chain
    radar: Points | None
    market: float | None
    official: float | None
    official_index: float | None
    digest: str | None


class MarketMonth(BaseModel):
    month: int
    kind: Literal["frozen", "live", "after"]
    made_at: str | None
    rows: list[MarketRow]


class Market(BaseModel):
    online: bool
    months: list[MarketMonth]


class Proposal(BaseModel):
    chain: Chain
    ticker: str
    quarter: int
    db: float
    sureness: float
    side: Literal["buy", "short", "none"]
    reason: str


class Desk(BaseModel):
    blocked: bool
    quarter: int | None
    rule: Rule
    proposals: list[Proposal]


class NewOrder(BaseModel):
    chain: Chain
    rule: Rule = "follow"
    override: bool = Field(default=False, description="Place it although the safety checks have not passed")


class Order(BaseModel):
    id: int
    chain: Chain
    ticker: str
    quarter: int
    rule: Rule
    side: Literal["buy", "short"]
    amount: float
    overridden: bool
    price: float
    placed_at: str
    closed_at: str | None
    latest: float | None
    result: float | None
