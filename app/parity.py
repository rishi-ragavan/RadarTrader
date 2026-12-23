"""python3 app/parity.py DB   (run from the folder above app/): the Rust results must equal the original Python ones."""
import json, sqlite3, sys, time, numpy as np
sys.path.insert(0, '.')
import publish
t = time.time(); P = publish.build(sys.argv[1]); print(f'Python {time.time() - t:.1f} s')
db = sqlite3.connect('app/app.db'); worst = {}
def same(name, a, b, tol):
    a, b = np.array(a, float), np.array(b, float); assert a.shape == b.shape, (name, a.shape, b.shape); worst[name] = float(np.nanmax(np.abs(a - b))); assert worst[name] <= tol, (name, worst[name])
R = {(c, q): v for c, q, *v in db.execute('SELECT chain, quarter, lot, lotSe, roof, roofSe, areas FROM chain_quarter')}
assert set(R) == {(c, q) for c, q, *_ in P['lot']}
same('lot index', [r[2:] for r in P['lot']], [[*R[c, q][:2], R[c, q][4]] for c, q, *_ in P['lot']], 6e-5)
same('roof index', [r[2:4] for r in P['roof']], [R[c, q][2:4] for c, q, *_ in P['roof']], 6e-5)
n, left, last, g, e = db.execute('SELECT readings, leftOut, lastPass, gates, evidence FROM snapshot ORDER BY id DESC').fetchone(); g, e = json.loads(g), json.loads(e)
assert (n, left, last) == (P['readings'], P['left_out'], P['last'])
same('Saturday check', [P['gates']['G2']['db'], P['gates']['G2']['se']], [g['saturday']['db'], g['saturday']['se']], 1e-6)
same('drift', [P['gates']['G3'][k] for k in ('roof_sd', 'lot_sd')], [g['drift'][k] for k in ('roof_sd', 'lot_sd')], 1e-5)
same('random halves', [P['gates']['G3'][k] for k in ('split_lot', 'split_roof')], [g['drift'][k] for k in ('split_lot', 'split_roof')], .04)       # different random draws
H = {(h['holiday'], h['year'], h['chain'], h['kind']): (h['db'], h['looks'], h['lower']) for h in e['holidays']}; assert set(H) == {tuple(h[:4]) for h in P['hol']}
same('holidays', [h[4:] for h in P['hol']], [H[tuple(h[:4])] for h in P['hol']], 6e-4)
W = {(w['kind'], w['chain']): w['days'] for w in e['week']}; same('weekdays', [w[2:] for w in P['week']], [W[w[0], w[1]] for w in P['week']], 6e-4)
same('Costco years', [c for c in P['costco']], [[c['from'], c['saturday'], c['saturday_range'], c['sunday'], c['sunday_range']] for c in e['costco']], 6e-4)
wrong = 0
for s in P['store']:
    out, m, h = db.execute('SELECT excluded, monthly, holidays FROM store WHERE id=?', (s['id'],)).fetchone(); m = json.loads(m); assert out == s['out'], s['id']
    for a, b in ((s['L'], m['lot']), (s['R'], m['roof']), ([v for _, v in sorted(s['h'])], [v for _, v in json.loads(h)])): assert len(a) == len(b) and all((x is None) == (y is None) and (x is None or abs(x - y) <= 1) for x, y in zip(a, b)), s['id']; wrong += sum(x != y for x, y in zip(a, b))
print(len(P['store']), 'stores,', wrong, 'monthly values differ in the last digit'); print('largest differences', {k: float(f'{v:.1g}') for k, v in worst.items()}); print('ok')
