import csv, sys, statistics as st, collections
f=sys.argv[1]; scope='crates/'
rows=[r for r in csv.DictReader(open(f),delimiter='\t') if r['path'].startswith(scope)]
bad=[r for r in rows if r['status']!='ok']; rows=[r for r in rows if r['status']=='ok']
I=lambda r,k:int(r[k])
N=len(rows); pct=lambda n:f"{n} ({100*n/N:.1f}%)"
print('files',N,'non-ok',len(bad),'median sloc',st.median(I(r,'sloc') for r in rows),'mean',round(sum(I(r,'sloc') for r in rows)/N))
print('total sloc',sum(I(r,'sloc') for r in rows))
L=lambda r:I(r,'sloc')>2000
print('sloc>2000',pct(sum(map(L,rows))),'>5000',sum(I(r,'sloc')>5000 for r in rows))
ex=lambda r:r['facade']=='1' or r['generated']=='1'
print('facades',sum(r['facade']=='1' for r in rows),'generated',sum(r['generated']=='1' for r in rows), [r['path'] for r in rows if r['generated']=='1'][:10])
defs={'A use only (priv)':lambda r:I(r,'use_leaves_priv'),
      'B use(priv)+inline full paths':lambda r:I(r,'use_leaves_priv')+I(r,'inline_full'),
      'C use(priv)+inline modules':lambda r:I(r,'use_leaves_priv')+I(r,'inline_mod'),
      'D distinct source modules (use+inline)':lambda r:I(r,'use_mods')+I(r,'inline_mod'),
      'E use all incl pub use':lambda r:I(r,'use_leaves')}
for name,fn in defs.items():
    over=[r for r in rows if fn(r)>40 and not ex(r)]
    either=[r for r in rows if (fn(r)>40 and not ex(r)) or L(r)]
    print(f"{name}: >30 {sum(fn(r)>30 and not ex(r) for r in rows)}, >40 {pct(len(over))}, either limit {pct(len(either))}")
    if name.startswith('B') or name.startswith('C'):
        c=collections.Counter(r['path'].split('/')[1] for r in either); print('   by crate',c.most_common(8))
print('globs total',sum(I(r,'globs') for r in rows),'files with glob',sum(I(r,'globs')>0 for r in rows))
print('fn-body use leaves total',sum(I(r,'fn_body_use_leaves') for r in rows))
print('files with test items removed',sum(I(r,'removed_cfg_test')+I(r,'removed_other_test_gates')>0 for r in rows),'other gates',sum(I(r,'removed_other_test_gates') for r in rows))
print('\nTop 15 by sloc'); 
for r in sorted(rows,key=lambda r:-I(r,'sloc'))[:15]: print(f"| {I(r,'sloc'):,} | {I(r,'phys_total'):,} | {r['use_leaves_priv']} | {r['inline_full']} | {r['inline_mod']} | {r['path'][7:]} |")
print('\nTop 12 by use(priv), non-facade')
for r in sorted([r for r in rows if not ex(r)],key=lambda r:-I(r,'use_leaves_priv'))[:12]: print(f"| {I(r,'sloc'):,} | {r['use_leaves_priv']} | {r['use_mods']} | {r['inline_full']} | {r['inline_mod']} | {r['path'][7:]} |")
print('\nTop 8 by inline full')
for r in sorted(rows,key=lambda r:-I(r,'inline_full'))[:8]: print(f"| {I(r,'sloc'):,} | {r['inline_full']} | {r['inline_mod']} | {r['inline_syn_full']} | {r['path'][7:]} |")
