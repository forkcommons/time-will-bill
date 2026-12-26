"""Shows the old functions that a parity file marks as not needed (none:), with the reason. python tools/list_none.py <area>..."""
import csv,sys,pathlib
sys.stdout.reconfigure(encoding="utf-8")
R=pathlib.Path(__file__).resolve().parent.parent
f={r['id']:r for r in csv.DictReader(open(R/'parity/functions.csv',encoding='utf-8'))}
for a in sys.argv[1:] or [p.stem for p in (R/'parity').glob('*.csv') if p.stem!='functions']:
    for r in csv.DictReader(open(R/f'parity/{a}.csv',encoding='utf-8')):
        if 'none:' in r['where']: x=f[r['id']]; print(a,r['id'],x['kind'],'|',x['function'][:50],'|',x['detail'][:70],'=>',r['where'][:150],r.get('note','')[:60])
