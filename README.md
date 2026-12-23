<div align="center">

# 📡 RadarTrader

**Can you trade retail stocks by watching parking lots from space?**

RadarTrader reads free satellite radar over store parking lots, works out whose lots are getting fuller, and turns that into long/short signals.

![Rust](https://img.shields.io/badge/Rust-engine-b7410e?logo=rust&logoColor=white)
![Python](https://img.shields.io/badge/FastAPI-17_endpoints-009688?logo=fastapi&logoColor=white)
![React](https://img.shields.io/badge/React-TypeScript-3178c6?logo=react&logoColor=white)
![Prisma](https://img.shields.io/badge/Prisma-SQLite-2d3748?logo=prisma&logoColor=white)
![Cost](https://img.shields.io/badge/data_cost-%240-2e6f8e)

<img src="docs/lot.png" alt="A Costco lot in the Dallas area outlined on an aerial photo, with a year of radar readings beside it" width="900">

</div>

## The idea

Hedge funds pay a lot of money for satellite photos of parking lots. More cars means more shoppers, and more shoppers might mean a good quarter. I wanted to see how far you could get for **$0**.

Free satellite photos are too blurry to see cars. Free satellite *radar* is too, but it has a trick: parked cars are metal boxes, and metal boxes bounce radar straight back up. A full lot shines brighter than an empty one. You can't count the cars, but you can tell when a lot looks different from its usual self.

Radar also works at night and through clouds, and Europe's Sentinel-1 satellites have been passing over the same stores at about 6 pm for years. So the history is just sitting there.

**The trade:** if Costco's lots are getting fuller compared with everyone else's, buy Costco. If Home Depot's are getting emptier, short it.

## Does it work?

The sensor does. The trading part hasn't proven itself yet, and the app says so.

| | |
|---|---|
| 📊 **Data** | 300,000+ radar readings, 9 years, 390 stores in the first 25 areas (60 planned) |
| 🏪 **Spots closed stores** | 0.95 AUC on 144 stores it hadn't seen before (0.5 is guessing, 1 is perfect) |
| ⚡ **Speed** | The Rust engine does in 0.7 s what my Python version did in 16.8 s, with the same answers |
| 🚧 **Trading** | Paused by its own safety check. Store roofs should never change, but they drift by 0.034 dB and the limit is 0.030 |

My favourite bit is Thanksgiving. Walmart used to open that evening for Black Friday deals, then started closing for the day in 2020. Nobody told the radar, and it noticed anyway:

<img src="docs/evidence.png" alt="Walmart lots on Thanksgiving: well above usual in 2018 and 2019, well below usual every year since 2020" width="900">

## A quick tour

**Map.** Search for any shop in the US, click its parking lot and hit **Measure**. About a minute later you get a year of evenings for that exact lot.

<img src="docs/map.png" alt="Map of the US with a dot for every store measured" width="900">

**Chains.** Whose lots look fuller than a year ago, how sure we are, and whether the safety checks passed.

<img src="docs/chains.png" alt="Costco fuller, Home Depot emptier and three chains too close to call, beside the safety checks" width="900">

**Market test.** Kalshi has contracts that pay out on real foot traffic at these same five chains, so there's a scoreboard. The market is winning.

<img src="docs/market.png" alt="Radar estimates against market prices for five chains" width="900">

**Practice trades.** Pretend orders at real share prices. If a safety check fails, orders are held back unless you override it, and overrides get marked.

<img src="docs/practice.png" alt="The rule says buy Costco and short Home Depot, but orders are held back" width="900">

## Get started

You'll need [Rust](https://rustup.rs), [Node](https://nodejs.org) 22.12+ and [Python](https://python.org) 3.11+. Built and tested on a Mac. No API keys, no accounts.

```bash
git clone https://github.com/rishi-ragavan/RadarTrader.git
cd RadarTrader/app
npm run setup
npm start
```

Open **http://127.0.0.1:8000** and click around. It comes with sample results, so there's something to look at straight away. The API docs are at http://127.0.0.1:8000/docs.

| Want to... | Run this from `app/` |
|---|---|
| Run the tests | `npm test` |
| Measure a lot from the terminal | `cargo run --release -- measure 32.6200 -96.9095` |
| Collect all the raw radar yourself (about a day) | `cargo run --release -- collect 2018-01-01` |
| Run the safety checks on what you collected | `cargo run --release -- gates` |
| Rebuild the app's results | `npm run refresh` |

> It's built for one person on one computer. There are no logins, so don't put it on the open internet.

## How it works

```mermaid
flowchart LR
    A[Sentinel-1 radar] --> E
    B[OpenStreetMap<br/>lot outlines] --> E
    C[Kalshi and<br/>share prices] --> E
    E[Rust engine] <--> D[(SQLite<br/>Prisma schema)]
    E --> F[PyO3 bridge] --> G[FastAPI] --> H[React app]
```

Rain, wet tarmac and satellite wobble all change the radar signal more than shoppers do. The fix is to compare stores **inside the same satellite pass**, where they all get the same weather:

```
reading = this store's normal + this pass + this chain this quarter + noise
```

Solve that (it's a two-way fixed-effects regression) and the weather cancels out. What's left is how each chain is doing against the others.

Then come the checks that stop me fooling myself:

- **Roofs go through the same maths.** Roofs don't go shopping. If they "move" too, the signal is junk and trading stops.
- **No trade inside the margin of error.** A change has to be at least 2 standard errors from zero.
- **Rules were set before the final test.** 35 areas are being saved for one fair test at the end.

More detail on the code and the stats is in [`app/README.md`](app/README.md).

<details>
<summary><b>What's in the repo</b></summary>

| Path | What it is |
|---|---|
| `app/engine/` | The Rust core: collecting, statistics, measuring, orders |
| `app/bridge/` | Lets Python call the Rust code |
| `app/api/` | FastAPI endpoints and their tests |
| `app/prisma/` | Database schema and migrations |
| `app/web/` | React front end |
| `app/demo.db` | Sample results so the app isn't empty |
| `lots.json` | 880 store lots and roofs, picked once and never changed |
| `index.py`, `collect.py`, `lots.py` | The original Python version, kept to check the Rust one against |

</details>

## What it can't do

- **Count cars.** One radar pixel is bigger than a car.
- **Be sure about one evening.** It caught 62% of closed stores from a single pass, and wrongly flags about 5% of normal evenings.
- **Make you rich.** No link to share prices has been shown yet. It's slow, too: this is a few trades a year, not high-frequency trading.

I also tried spotting shutdowns at a Texas gas export plant from its flare, using a weather satellite. The satellite could see some of the flares, but my confirmation signal caught 0 of the 12 shutdowns I'd held back, so I dropped it.

## Credits

Contains modified Copernicus Sentinel data 2018–2026, via Microsoft's Planetary Computer. Lots, places and maps © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), served by Overpass, Nominatim and OpenFreeMap. Aerial photos from USGS.

Not investment advice. Please don't bet your rent on a parking lot.
