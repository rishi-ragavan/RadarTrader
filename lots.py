"""Stage 1: freeze the store list. Usage: python3 lots.py   (writes lots.json once; delete it to redo)

Stores are chosen in 1-degree cells holding all five chains, equal numbers per chain in each cell,
because the index only ever compares chains inside one radar pass over one cell."""
import collections, json, math, os, random, re, time, urllib.error, urllib.parse, urllib.request

CHAINS = ['Walmart', 'Target', 'HomeDepot', 'Lowes', 'Costco']
PER_CELL, MIN_PER_CELL, MIN_LOT_M2, RADIUS_M, SEED = 5, 2, 8000, 60, 2018
PREFIX = '''PREFIX osmkey: <https://www.openstreetmap.org/wiki/Key:>
PREFIX geo: <http://www.opengis.net/ont/geosparql#>
PREFIX ss: <https://qlever.cs.uni-freiburg.de/spatialSearch/>
'''

def sparql(query):
    body = urllib.parse.urlencode({'query': PREFIX + query}).encode()
    for _ in range(8):
        try:
            r = urllib.request.Request('https://qlever.dev/api/osm-planet', body, {'User-Agent': 'parking-signal/1.0', 'Accept': 'application/sparql-results+json'})
            return json.load(urllib.request.urlopen(r, timeout=240))['results']['bindings']
        except urllib.error.HTTPError as e:
            if e.code != 429: raise
            time.sleep(35)                               # server allows 30 s of query time per minute
    raise SystemExit('map server still rate-limiting; try later')

def ring(wkt): return [[round(float(v), 6) for v in p.split()] for p in re.search(r'\(([-\d., ]+)\)', wkt)[1].split(',')]
def m2(r):
    k = math.cos(math.radians(r[0][1])) * 111320 * 110950
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(r, r[1:]))) / 2 * k

def main():
    if os.path.exists('lots.json'): raise SystemExit('lots.json exists and is frozen')
    random.seed(SEED); S = json.load(open('osm_stores.json')); cells = collections.defaultdict(lambda: collections.defaultdict(list))
    for c in CHAINS:
        for sid, lat, lon, _, name in S[c]:
            if sid.startswith('way') and -125 < lon < -66 and 24 < lat < 50 and (c != 'Walmart' or 'Supercenter' in (name or '')):
                cells[f'{math.floor(lat)},{math.floor(lon)}'][c].append((sid, lat, lon))
    cand = {}
    for cell, by in cells.items():
        if all(len(by[c]) >= MIN_PER_CELL for c in CHAINS):
            for c in CHAINS:
                for sid, lat, lon in random.sample(by[c], min(len(by[c]), 2 * PER_CELL)): cand[sid] = dict(store=sid, chain=c, cell=cell, lat=lat, lon=lon)
    ids = list(cand); print('candidates', len(ids), flush=True)
    for k in range(0, len(ids), 800):
        v = ' '.join(f'<https://www.openstreetmap.org/{i}>' for i in ids[k:k + 800])
        for b in sparql(f'SELECT ?s ?w WHERE {{ VALUES ?s {{ {v} }} ?s geo:hasGeometry/geo:asWKT ?w }}'):
            cand[b['s']['value'].split('org/')[-1]]['roof'] = ring(b['w']['value'])
        for b in sparql(f'''SELECT ?s ?w ?t WHERE {{ VALUES ?s {{ {v} }} ?s geo:hasGeometry/geo:asWKT ?sw .
            SERVICE ss: {{ _:c ss:algorithm ss:libspatialjoin ; ss:joinType ss:within-dist ; ss:left ?sw ; ss:right ?w ; ss:maxDistance {RADIUS_M} ; ss:payload ?t .
            {{ ?p osmkey:amenity "parking" . ?p geo:hasGeometry/geo:asWKT ?w . OPTIONAL {{ ?p osmkey:parking ?t }} }} }} }}'''):
            if b.get('t', {}).get('value') in ('underground', 'multi-storey', 'street_side', 'rooftop', 'lane') or 'POLYGON' not in b['w']['value']: continue
            s = cand[b['s']['value'].split('org/')[-1]]; r = ring(b['w']['value'])
            if m2(r) > m2(s['lot']) if 'lot' in s else m2(r) >= MIN_LOT_M2: s['lot'] = r
        print('looked up', min(k + 800, len(ids)), flush=True)
    out, seen = [], set()
    good = collections.defaultdict(lambda: collections.defaultdict(list))
    for s in cand.values():
        key = json.dumps(s.get('lot'))
        if 'lot' in s and 'roof' in s and key not in seen: seen.add(key); good[s['cell']][s['chain']].append(s)   # two stores never share one lot
    for cell, by in sorted(good.items()):
        n = min(PER_CELL, *(len(by[c]) for c in CHAINS))
        if n >= MIN_PER_CELL: out += [s for c in CHAINS for s in by[c][:n]]
    for s in out: s['lot_m2'], s['roof_m2'] = round(m2(s['lot'])), round(m2(s['roof']))
    json.dump(out, open('lots.json', 'w'))
    print('cells', len({s['cell'] for s in out}), dict(collections.Counter(s['chain'] for s in out)))

if __name__ == '__main__': main()
