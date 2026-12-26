"""Gives every line of the list of old functions a fixed id and its area name. Run once: python tools/make_function_list.py <notes>/functions.csv"""
import csv,json,sys,pathlib
R=pathlib.Path(__file__).resolve().parent.parent
area={b:a for a,v in json.load(open(R/'tools/areas.json')).items() for b in v}
rows=list(csv.DictReader(open(sys.argv[1],encoding='utf-8-sig')))
with open(R/'parity/functions.csv','w',encoding='utf-8',newline='\n') as f:
    w=csv.writer(f,lineterminator='\n'); w.writerow(['id','step','area','kind','function','detail','old'])
    n=out=0
    for i,r in enumerate(rows,1):
        if r['step']=='-': out+=1; continue
        w.writerow([f'F{i:05}',r['step'],area[r['area']],r['kind'],r['function'],r['detail'],r['where in the old program']]); n+=1
print(n,'functions,',out,'left out (donation prompts, usage statistics)')
