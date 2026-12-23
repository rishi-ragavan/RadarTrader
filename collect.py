"""Stage 2: radar readings. Usage: python3 collect.py [START_DATE]   (default: last 45 days, for the nightly run)

Safe to stop and rerun: a scene is committed together with its 'done' marker, and finished scenes are skipped."""
import datetime as D, json, math, os, sqlite3, sys, threading, time, urllib.error, urllib.request
from concurrent.futures import ThreadPoolExecutor
from lots import m2

API, COL = 'https://planetarycomputer.microsoft.com/api', 'sentinel-1-rtc'
THREADS, MAX_POLYS, MIN_VALID = 4, 32, .95
SCHEMA = '''PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS looks(store TEXT, kind TEXT, scene TEXT, cell TEXT, chain TEXT, orbit INT, platform TEXT, sensed_at TEXT, fetched_at TEXT,
  vh_median REAL, vh_mean REAL, valid_px REAL, PRIMARY KEY(store, kind, scene)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS done(cell TEXT, scene TEXT, asked INT, kept INT, fetched_at TEXT, PRIMARY KEY(cell, scene));'''

def connect(path='signal.db'):
    db = sqlite3.connect(path); db.executescript(SCHEMA); return db
def post(url, body):
    err = None
    for k in range(6):
        try: return json.load(urllib.request.urlopen(urllib.request.Request(url, json.dumps(body).encode(), {'User-Agent': 'parking-signal/1.0', 'Content-Type': 'application/json'}), timeout=90))
        except (urllib.error.URLError, TimeoutError, ConnectionError, json.JSONDecodeError) as e: err = e; time.sleep(2 ** k)
    raise RuntimeError(f'gave up on {url[-90:]}: {err}')
def search(stores, start, end):
    body = {'collections': [COL], 'datetime': f'{start}T00:00:00Z/{end}T23:59:59Z', 'limit': 250, 'query': {'sat:orbit_state': {'eq': 'ascending'}},
            'intersects': {'type': 'MultiPoint', 'coordinates': [[s['lon'], s['lat']] for s in stores]}}
    out = []
    while True:
        r = post(f'{API}/stac/v1/search', body); out += r['features']
        nxt = [l for l in r.get('links', []) if l['rel'] == 'next']
        if not nxt or not r['features']: return out
        body = {**body, **nxt[0]['body']}
def inside(x, y, geom):
    for P in ([geom['coordinates']] if geom['type'] == 'Polygon' else geom['coordinates']):
        c = False
        for a, b in zip(P[0], P[0][1:]):
            if (a[1] > y) != (b[1] > y) and x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0]: c = not c
        if c: return True
    return False
def read_scene(item, stores):
    polys = [(s, k) for s in stores if inside(s['lon'], s['lat'], item['geometry']) for k in ('lot', 'roof')]; rows = []; now = D.datetime.now(D.UTC).isoformat(timespec='seconds'); p = item['properties']
    for n in range(0, len(polys), MAX_POLYS):
        part = polys[n:n + MAX_POLYS]
        r = post(f"{API}/data/v1/item/statistics?collection={COL}&item={item['id']}&assets=vh",
                 {'type': 'FeatureCollection', 'features': [{'type': 'Feature', 'properties': {}, 'geometry': {'type': 'Polygon', 'coordinates': [s[k]]}} for s, k in part]})
        if len(r['features']) != len(part): raise RuntimeError('service returned a different number of polygons than asked')
        for (s, k), f in zip(part, r['features']):
            q = next(iter(f['properties']['statistics'].values()))
            # valid_percent describes the bounding box, not the polygon, so compare valid pixels with the polygon's own area
            if q['valid_pixels'] >= MIN_VALID * m2(s[k]) / 100 and (q['median'] or 0) > 0:
                rows.append((s['store'], k, item['id'], s['cell'], s['chain'], p['sat:relative_orbit'], p['platform'], p['datetime'], now, 10 * math.log10(q['median']), 10 * math.log10(q['mean']), q['valid_pixels']))
    return item['id'], len(polys), rows, now

def main(start=None):
    db = connect(); end = D.date.today(); start = start or str(end - D.timedelta(45)); cells = {}; t0 = time.time(); calls = failed = 0
    for s in json.load(open('lots.json')): cells.setdefault(s['cell'], []).append(s)
    done = set(db.execute('SELECT cell, scene FROM done'))
    order = sorted(cells, key=lambda c: hash_order(c))            # spread the first cells across the country
    with ThreadPoolExecutor(THREADS) as ex:
        for n, cell in enumerate(order, 1):
            try: todo = [i for i in search(cells[cell], start, end) if (cell, i['id']) not in done]
            except RuntimeError as e: print('SEARCH FAILED', cell, e, flush=True); failed += 1; continue
            def safe(i):
                try: return read_scene(i, cells[cell])
                except RuntimeError as e: print('FAILED', i['id'], e, flush=True)
            asked = kept = 0
            for r in ex.map(safe, todo):
                if r is None: failed += 1; continue
                scene, a, rows, now = r; asked += a; kept += len(rows); calls += 1
                with db:
                    db.executemany('INSERT OR REPLACE INTO looks VALUES(?,?,?,?,?,?,?,?,?,?,?,?)', rows)
                    db.execute('INSERT OR REPLACE INTO done VALUES(?,?,?,?,?)', (cell, scene, a, len(rows), now))
            print(f'{n}/{len(order)} cell {cell}: {len(todo)} scenes, kept {kept}/{asked} readings, {time.time() - t0:.0f}s', flush=True)
            if asked > 300 and kept < .5 * asked: raise SystemExit('over half the readings were rejected: a filter or the source has changed')
    if failed: raise SystemExit(f'{failed} requests failed; rerun to retry them')
def hash_order(c):
    import hashlib; return hashlib.md5(c.encode()).hexdigest()

if __name__ == '__main__': main(*sys.argv[1:])
