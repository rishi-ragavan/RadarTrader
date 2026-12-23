"""python3 test_pipeline.py : plant a known answer in fake data and check the index finds it."""
import numpy as np, pandas as pd
from collect import inside
from index import load, yoy, index, closed_days, clean, rebuilt
from lots import CHAINS, m2

def fake(rng, signal, n_cells=30):
    """2 stores per chain; heavy shared weather noise and a 0.3 dB satellite step that must cancel; store noise 0.48 dB;
    Costco dips on weekends until its hours change, and store 0Target0 is built in 2021"""
    days = pd.date_range('2020-02-03', '2023-01-28', freq='12D'); rows = []
    for c in range(n_cells):
        wx = rng.normal(0, .5, len(days)) + .3 * (days > '2021-06-29')
        for ch in CHAINS:
            for s in range(2):
                base = rng.normal(-17, 2)
                for i, d in enumerate(days):
                    m = d.to_period('M') - 1; q = m.year * 4 + (m.month - 1) // 3
                    odd = (-.9 if ch == 'Costco' and (d.weekday() == 6 or d.weekday() == 5 and d < pd.Timestamp('2021-07-01')) else 0)
                    new = -4 if (c, ch, s) == (0, 'Target', 0) and d.year < 2021 else 0
                    for kind in ('lot', 'roof'):
                        rows.append((f'{c}{ch}{s}', kind, f'{30 + c},-90', ch, 1, 'x', d, base + wx[i] + new + (signal.get((ch, q), 0) + odd if kind == 'lot' else 0) + rng.normal(0, .48), q, False))
    return pd.DataFrame(rows, columns='store kind cell chain orbit platform day y q closed'.split())

rng = np.random.default_rng(1); quarters = range(2020 * 4, 2023 * 4)
sig = {(c, q): rng.normal(0, .3) for c in CHAINS for q in quarters}
x = fake(rng, sig); assert rebuilt(x) == {'0Target0'}, rebuilt(x)
x = clean(x); assert not ((x.chain == 'Costco') & (x.day.dt.weekday >= 5)).any() and (x.day.dt.weekday >= 5).any()
I = index(yoy(x, 'lot')); J = index(yoy(x, 'roof'))
want = pd.Series({(c, q): (sig[c, q] - np.mean([sig[k, q] for k in CHAINS])) - (sig[c, q - 4] - np.mean([sig[k, q - 4] for k in CHAINS])) for c, q in I.index})
z = (I['mean'] - want) / I['sem']
assert len(I) == 40, len(I)
assert np.corrcoef(I['mean'], want)[0, 1] > .9, 'planted signal not recovered'
assert .6 < z.std() < 1.6 and abs(z.mean()) < .4, ('standard errors are wrong', z.std(), z.mean())
assert (J['mean'] / J['sem']).std() < 1.6, 'roofs show a signal that is not there'
assert pd.Timestamp('2026-04-05') in closed_days([2026]) and pd.Timestamp('2026-11-26') in closed_days([2026]) and pd.Timestamp('2025-11-27') in closed_days([2025])
sq = [[0, 0], [.001, 0], [.001, .001], [0, .001], [0, 0]]
assert inside(.0005, .0005, {'type': 'Polygon', 'coordinates': [sq]}) and not inside(.002, .0005, {'type': 'Polygon', 'coordinates': [sq]}) and 12000 < m2(sq) < 12500
print(f'ok: correlation with planted signal {np.corrcoef(I["mean"], want)[0, 1]:.2f}, error/SE spread {z.std():.2f}, roof spread {(J["mean"] / J["sem"]).std():.2f}')
