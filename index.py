"""Stage 3: chain index and the go/no-go gates. Usage: python3 index.py

Inside each cell:  vh_dB = store x orbit + pass + chain x quarter + noise.
'pass' (one orbit on one date) absorbs weather and satellite calibration, so only differences BETWEEN chains survive.
Cells are independent, so the spread across cells gives an honest standard error."""
import sys
import numpy as np, pandas as pd
from dateutil.easter import easter
from collect import connect

MIN_CELLS = 8
REBUILT_DB = 2.0       # frozen 2026-12-23 with the rules in clean(), after seeing only the areas in SEEN
SEEN = set('26,-81 29,-99 32,-111 32,-118 32,-97 33,-112 33,-113 34,-119 37,-122 37,-78 38,-122 38,-77 38,-91 38,-95 39,-105 39,-85 40,-75 40,-76 41,-112 42,-89 43,-117 45,-123 47,-118 47,-123 48,-123'.split())
def closed_days(years):
    d = set()
    for y in years:
        nov1 = pd.Timestamp(y, 11, 1); d |= {pd.Timestamp(easter(y)), pd.Timestamp(y, 12, 25), nov1 + pd.Timedelta(days=(3 - nov1.weekday()) % 7 + 21)}
    return d
def load(db):
    x = pd.read_sql('SELECT store, kind, cell, chain, orbit, platform, sensed_at, vh_median y FROM looks', db)
    lon = x.cell.str.split(',').str[1].astype(float) + .5
    x['day'] = (pd.to_datetime(x.sensed_at, utc=True, format='ISO8601').dt.tz_localize(None) + pd.to_timedelta(lon / 15, unit='h')).dt.normalize()   # local solar date
    x = x.groupby(['store', 'kind', 'cell', 'chain', 'orbit', 'platform', 'day'], as_index=False).y.mean()    # overlapping slices of one pass
    m = x.day.dt.to_period('M') - 1                       # retail quarters: Feb-Apr = Q1 ... Nov-Jan = Q4
    x['q'] = m.dt.year * 4 + (m.dt.month - 1) // 3
    x['closed'] = x.day.isin(closed_days(range(2017, 2031)))
    return x
def rebuilt(x):
    """stores whose roof moved more than REBUILT_DB between any two years, against the other roofs in the same pass: built, rebuilt or re-roofed"""
    r = x[(x.kind == 'roof') & ~x.closed].copy(); r['z'] = r.y - r.groupby(['store', 'orbit']).y.transform('mean'); r['z'] -= r.groupby(['cell', 'orbit', 'day']).z.transform('median')
    t = r.groupby(['store', r.day.dt.year]).z.agg(['mean', 'size']); t = t['mean'][t['size'] >= 5].unstack(); s = t.max(axis=1) - t.min(axis=1)
    return set(s[s > REBUILT_DB].index)
def clean(x):
    """drop rebuilt stores, and Costco on weekends: it closed at 6 pm, about when the satellite passes, and moved Saturday to 7 pm in mid-2025"""
    return x[~x.store.isin(rebuilt(x)) & ~((x.chain == 'Costco') & (x.day.dt.weekday >= 5))]
def cell_effects(g, chains):
    """chain x quarter effects for one cell, relative to the other chains that quarter"""
    p = g.groupby(['orbit', 'day']).chain.transform('nunique'); g = g[p >= len(chains) - (g.day.dt.weekday >= 5)]      # every pass must compare all chains; weekends may lack Costco
    if g.empty: return None
    y = g.y.to_numpy(float).copy(); s = pd.factorize(g.store + '/' + g.orbit.astype(str))[0]; d = pd.factorize(g.day.astype(str) + '/' + g.orbit.astype(str))[0]
    keys, cq = np.unique(g.chain.to_numpy(str).astype(object) + '|' + g.q.astype(str).to_numpy(object), return_inverse=True)
    X = np.zeros((len(y), len(keys))); X[np.arange(len(y)), cq] = 1; Z = np.column_stack([y, X])
    for _ in range(200):                                   # sweep out both sets of fixed effects
        old = Z.copy()
        for f in (s, d):
            n = np.bincount(f); M = np.zeros((len(n), Z.shape[1])); np.add.at(M, f, Z); Z -= (M / n[:, None])[f]
        if np.abs(Z - old).max() < 1e-7: break
    b = np.linalg.lstsq(Z[:, 1:], Z[:, 0], rcond=1e-6)[0]
    t = pd.Series(b, pd.MultiIndex.from_tuples([(k.split('|')[0], int(k.split('|')[1])) for k in keys])).unstack(0)
    return t.dropna().pipe(lambda t: t.sub(t.mean(axis=1), axis=0))
def yoy(x, kind):
    """long table: cell, chain, q, change against the same quarter a year earlier (dB, relative to peers)"""
    x = x[(x.kind == kind) & ~x.closed]; chains = sorted(x.chain.unique()); out = []
    for cell, g in x.groupby('cell'):
        t = cell_effects(g, chains)
        if t is not None and len(t):
            c = (t - t.reindex(t.index - 4).set_axis(t.index)).dropna()
            if len(c): out.append(c.rename_axis(index='q', columns='chain').stack().rename('dy').reset_index().assign(cell=cell))
    return pd.concat(out) if out else pd.DataFrame(columns=['q', 'chain', 'dy', 'cell'])
def index(c):
    g = c.groupby(['chain', 'q']).dy.agg(['mean', 'sem', 'count']); return g[g['count'] >= MIN_CELLS]

def gates(x):
    """prints the gates; returns lot index, roof index, and the numbers behind the verdicts"""
    g = {}
    print('readings', len(x), '| cells', x.cell.nunique(), '| days', x.day.min().date(), 'to', x.day.max().date())
    # G2: does a partly fuller lot read higher? Saturday vs Tue/Wed, lot minus its own roof, clustered by cell
    w = x[~x.closed & (x.chain != 'Costco')].pivot_table(index=['cell', 'store', 'orbit', 'day'], columns='kind', values='y').dropna(); w['z'] = w['lot'] - w['roof']; w = w.reset_index()
    w['z'] -= w.groupby(['store', 'orbit', w.day.dt.to_period('Q')]).z.transform('mean'); wd = w.day.dt.weekday
    r = (w[wd == 5].groupby('cell').z.mean() - w[wd.isin([1, 2])].groupby('cell').z.mean()).dropna()
    if len(r) > 2: print(f'G2 Saturday minus Tue/Wed, without Costco: {r.mean():+.3f} dB, 95% CI {r.mean() - 1.96 * r.sem():+.3f} to {r.mean() + 1.96 * r.sem():+.3f} ({len(r)} cells)', 'PASS' if r.mean() > 1.96 * r.sem() else 'not shown')
    if len(r) > 2: g['G2'] = dict(db=r.mean(), se=r.sem(), cells=len(r), ok=bool(r.mean() > 1.96 * r.sem()))
    L, R = yoy(x, 'lot'), yoy(x, 'roof'); I, J = index(L), index(R)
    if len(I) < 10: print(f'G3 needs more history: {len(I)} chain-quarters have {MIN_CELLS}+ cells so far'); return I, J, g
    # G3: roofs should not move; lots should agree between random halves of the cells
    true_sd = lambda t: np.sqrt(max(0, t['mean'].var() - (t['sem'] ** 2).mean()))
    print(f'G3 roof: year-over-year SD {J["mean"].std():.3f} dB, of which beyond sampling noise {true_sd(J):.3f} (limit 0.030)', 'PASS' if true_sd(J) < .03 else 'FAIL')
    print(f'G3 lot:  year-over-year SD {I["mean"].std():.3f} dB, of which beyond sampling noise {true_sd(I):.3f}; typical SE {I["sem"].median():.3f}')
    rng = np.random.default_rng(0); cells = np.array(sorted(L.cell.unique())); rs = {'lot': [], 'roof': []}
    for _ in range(200):
        h = set(rng.permutation(cells)[:len(cells) // 2])
        for k, t in (('lot', L), ('roof', R)):
            a, b = (t[t.cell.isin(h) == v].groupby(['chain', 'q']).dy.mean() for v in (True, False)); j = pd.concat([a, b], axis=1).dropna(); rs[k].append(np.corrcoef(j.T)[0, 1])
    print(f'G3 split-half correlation: lots {np.mean(rs["lot"]):.2f}, roofs {np.mean(rs["roof"]):.2f} (lots must be clearly positive and above roofs)')
    a, b = np.mean(rs['lot']), np.mean(rs['roof'])
    g['G3'] = dict(roof_sd=true_sd(J), lot_sd=true_sd(I), split_lot=a, split_roof=b, ok=bool(true_sd(J) < .03 and a > b and a > .3))   # ponytail: .3 is my reading of 'clearly positive'
    return I, J, g

if __name__ == '__main__':
    raw = load(connect(*sys.argv[1:])); x = clean(raw)
    print(f'left out as rebuilt: {len(rebuilt(raw))} of {raw.store.nunique()} stores'); I, _, _ = gates(x)
    new = x[~x.cell.isin(SEEN)]
    if new.cell.nunique() >= MIN_CELLS: print('\nFair test, only areas not used to set the rules:'); gates(new)
    print('\nFor comparison, without the two rules:'); gates(raw)
    I.rename(columns={'mean': 'yoy_db', 'sem': 'se_db', 'count': 'cells'}).to_csv('index.csv')
