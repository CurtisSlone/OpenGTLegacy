# summary.py CENSUS_DIR [OTHER_ITEMS_TSV] [CENSUS_ITEMS_TSV]: totals per title and the worst 20 per category of
# `render-check audit`'s items.tsv. OTHER_ITEMS_TSV is another build's texture sweep (its drawn faces per item,
# and beside it rows.tsv with the faces it made at load). CENSUS_ITEMS_TSV is `render-check census`'s items.tsv
# (see-through faces). Writes CENSUS_DIR/summary.md. Plain Python, no packages.
import csv, sys, collections, os

d = sys.argv[1]
rows = list(csv.DictReader(open(os.path.join(d, 'items.tsv')), delimiter='\t'))
leg = {}
if len(sys.argv) > 2 and os.path.exists(sys.argv[2]):
    for r in csv.DictReader(open(sys.argv[2]), delimiter='\t'):
        leg[r['item']] = r
made = collections.Counter()
if len(sys.argv) > 2:
    rp = os.path.join(os.path.dirname(sys.argv[2]), 'rows.tsv')
    if os.path.exists(rp):
        for r in csv.DictReader(open(rp), delimiter='\t'):
            if r['imported'].startswith('made at load'):
                made[r['item']] += int(r['drawn_faces'] or 0)
rc = {}
if len(sys.argv) > 3 and os.path.exists(sys.argv[3]):
    for r in csv.DictReader(open(sys.argv[3]), delimiter='\t'):
        rc[r['id']] = r

I = lambda r, k: int(r[k] or 0)
cats = [
    ('left_out', 'triangles at the drawn level not drawn (record level - drawn)', lambda r: I(r, 'rec_level') - I(r, 'drawn')),
    ('lit_baked', 'lit triangles over a baked (non-white) vertex color (lit twice)', lambda r: I(r, 'lit_baked')),
    ('decal', 'triangles in decal / inner / lamp layers (no layer order, no depth bias)', lambda r: I(r, 'layer_decal')),
    ('draw_layer', 'triangles with a draw layer (no layer order, no depth bias)', lambda r: I(r, 'draw_layer')),
    ('coplanar', 'triangles coplanar with and overlapping another material\'s (z-fight)', lambda r: I(r, 'coplanar')),
    ('degenerate', 'degenerate triangles (repeated corner or no area)', lambda r: I(r, 'degenerate')),
    ('legacy_more', 'faces legacy drew (tex_sweep drawn faces) minus faces GT_Legacy draws', lambda r: (int(leg[r['id']]['drawn_faces']) - I(r, 'drawn')) if r['id'] in leg else 0),
    ('legacy_made', 'faces legacy made at load from stored files (passes GT_Legacy has no record of)', lambda r: made[r['id']]),
    ('see_through', 'faces drawn with every sample cut by the alpha rule (render-check census)', lambda r: I(rc[r['id']], 'see_through_faces') if r['id'] in rc else 0),
]
out = ['# render-check audit summary', '']
groups = collections.defaultdict(list)
for r in rows:
    groups[(r['title'], r['what'])].append(r)
cols = ['items', 'errors', 'rec_all', 'rec_level', 'drawn'] + [c[0] for c in cats]
out.append('| title | what | ' + ' | '.join(cols[:]) + ' |')
out.append('|' + '---|' * (len(cols) + 2))
for k in sorted(groups):
    g = groups[k]
    vals = [len(g), sum(1 for r in g if r['error']), sum(I(r, 'rec_all') for r in g), sum(I(r, 'rec_level') for r in g),
            sum(I(r, 'drawn') for r in g)]
    for name, _, f in cats:
        vals.append(sum(max(f(r), 0) for r in g if not r['error']))
    out.append('| %s | %s | ' % k + ' | '.join(str(v) for v in vals) + ' |')
out.append('')
for name, about, f in cats:
    out.append('## Worst 20: %s (%s)' % (name, about))
    out.append('')
    for k in sorted(groups):
        g = [r for r in groups[k] if not r['error']]
        w = sorted(g, key=lambda r: -f(r))[:20]
        w = [r for r in w if f(r) > 0]
        n = sum(1 for r in g if f(r) > 0)
        if not w:
            continue
        out.append('* **%s %s** (%d items with any): ' % (k[0], k[1], n) + ', '.join('`%s` %d' % (r['id'], f(r)) for r in w))
    out.append('')
open(os.path.join(d, 'summary.md'), 'w').write('\n'.join(out) + '\n')
print('\n'.join(out[:14]))
