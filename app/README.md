# RadarTrader

**How busy is that parking lot?** Parked cars bounce radar back to space. This app reads free Sentinel-1 satellite radar inside any US parking lot and says how its latest evenings compare with its own normal.

Rust engine · FastAPI · Prisma and SQLite · React and TypeScript

## What it does

| Page | What you get |
|---|---|
| **Map** | Search for a shop, click its lot, and a year of satellite passes is read in about a minute. Lots you add are re-read every day |
| **Chains** | Whose lots look fuller than a year ago, with 95% ranges and the safety checks |
| **Evidence** | What the radar has noticed: Black Friday crowds, holiday closures, Costco's longer Saturday |
| **Market test** | The radar against contracts that pay on the real foot traffic of the same five chains |
| **Practice trades** | Pretend orders at real prices, held back until the safety checks pass |

## Run it

Needs Rust, Node 22.12 or newer and Python 3.11 or newer. Setup starts you off with `demo.db`, the results from the first 25 areas. To rebuild them from raw radar, collect the readings first (`cargo run --release -- collect 2018-01-01`, about a day), then run `npm run refresh`.

```bash
npm run setup
```

```bash
npm start
```

Then open http://127.0.0.1:8000. The API describes itself at http://127.0.0.1:8000/docs.

| Command | Does |
|---|---|
| `npm test` | Rust tests, API tests and type checks |
| `npm run nightly` | Fetches new passes for the fixed stores and rebuilds the results. Put this in cron |
| `cargo run --release -- gates` | Prints the safety checks, including the fair test on areas not used to set the rules |
| `cargo run --release -- measure 32.6200 -96.9095` | Measures a lot from the terminal |
| `npm run db:view` | Browse the database in Prisma Studio |
| `npm run types` | Regenerates the front end's types from the API |

## How it fits together

```
 Sentinel-1 radar ─┐
 OpenStreetMap ────┼─► engine/ (Rust) ─► bridge/ (PyO3) ─► api/ (FastAPI) ─► web/ (React)
 Contract prices ──┘        │                                    │
                            └────────► app.db ◄── prisma/        └─► API description ─► TypeScript types
```

- **`engine/`** does all the work: collecting, statistics, measuring lots, market comparison, orders and database access. It is also a command-line program.
- **`bridge/`** lets Python call the engine. It releases Python's lock while Rust works, so a slow request never blocks the others.
- **`api/`** checks what comes in, describes what goes out, and serves the pages.
- **`prisma/`** is the one definition of the database. Prisma's Python and Rust clients are discontinued, so it handles structure and migrations, and Rust reads and writes the tables directly.
- **`web/`** gets its types from the API description, so a changed field breaks the build and not the page.

## The statistics

Inside each area: `reading = store on this orbit + pass + chain in this quarter + noise`. The pass term absorbs weather and satellite calibration, so only differences between chains survive. The spread across independent areas gives the margin of error. Store roofs run through the same maths as a placebo: they should never move.

The engine replaced an earlier Python version. `python3 app/parity.py DB`, run from the folder above, checks that every result is the same (it needs pandas). On 301,515 readings the Rust version takes 0.7 s and the Python one 16.8 s.

## What it can't do

- **Count cars.** A car is smaller than one radar pixel.
- **Be sure from one evening.** "Quieter than usual" caught 62% of evenings when a store was closed and wrongly flagged about 5% of ordinary ones.
- **Trade.** The drift check has not passed, no link to share prices has been tested, and contract prices are far more accurate than the radar.

It is built for one person on one machine: there are no accounts, so don't put it on the open internet as it is.

## Credits

Contains modified Copernicus Sentinel data 2018–2026, read through Microsoft's Planetary Computer. Lots, places and maps © OpenStreetMap contributors, served by Overpass, Nominatim and OpenFreeMap. Aerial photos: USGS. Not investment advice.
