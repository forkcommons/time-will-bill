"""Writes the first migration of each area from the tables of the old program, so that no stored field is lost.
Run once, with the Python of the old program: <old>/.venv/Scripts/python tools/make_schema.py <old> . After that the SQL files are edited by hand."""
import os,sys,csv,re,json,pathlib,tempfile,collections
OLD=os.path.abspath(sys.argv[1]); R=pathlib.Path(__file__).resolve().parent.parent
T=tempfile.mkdtemp().replace('\\','/')
os.environ.update(DATABASE_URL=f'sqlite:///{T}/x.db',SECRET_KEY='x'*40,FLASK_ENV='development',DATA_DIR=T,LOG_FILE=T+'/x.log',TESTING='1',REDIS_ENABLED='false')
sys.path.insert(0,OLD); sys.dont_write_bytecode=True; os.chdir(T)
import sqlalchemy as sa
from app import create_app,db
create_app({'TESTING':True,'SQLALCHEMY_DATABASE_URI':os.environ['DATABASE_URL']})
fn=list(csv.DictReader(open(R/'parity/functions.csv',encoding='utf-8')))
owner={r['function']:r['area'] for r in fn if r['kind']=='stored data'}
RES={'order','group','index','key','default','check','values','from','to','table','column','references','transaction','limit','where','primary','unique','case','when','end','offset'}
def q(n): return f'"{n}"' if n.lower() in RES else n
LEFT_OUT=('donat','supporter','telemetry','allow_analytics')
def lit(v):
    if isinstance(v,bool): return str(int(v))
    if isinstance(v,(int,float)): return str(v)
    return "'"+str(v).replace("'","''")+"'"
out=collections.defaultdict(list); skipped=[]; left=[]; wide=[]; kinds=collections.Counter()
for t in db.metadata.sorted_tables:
    a=owner.get(t.name)
    if a is None:
        cs=[x['area'] for x in fn if x['kind']=='data column' and x['function'].startswith(t.name+'.')]
        a=cs[0] if cs else None
    a=a or {'settings':'settings','users':'users','role_permissions':'users','user_roles':'users'}.get(t.name)
    if a is None: skipped.append(t.name); continue
    pk=[c.name for c in t.primary_key.columns]; L=[]
    for c in t.columns:
        y=c.type; note=''
        if any(w in c.name for w in LEFT_OUT): left.append(f'{t.name}.{c.name}'); continue
        if isinstance(y,sa.Float) or (isinstance(y,sa.Numeric) and (y.scale or 0)>4): wide.append(f'{t.name}.{c.name}:{y!r}')
        if isinstance(y,sa.Boolean): s='INTEGER'; k='bool'
        elif c.name in('lat','lng','radius_m','latitude','longitude','accuracy_m') or c.name.endswith(('_latitude','_longitude')): s='REAL'; k='real'
        elif t.name=='exchange_rates' and c.name=='rate': s='INTEGER'; k='dec8'
        elif isinstance(y,(sa.Numeric,sa.Float)): s='INTEGER'; k='dec4'
        elif isinstance(y,sa.Integer): s='INTEGER'; k='int'
        elif isinstance(y,sa.DateTime): s='TEXT'; k='instant'
        elif isinstance(y,sa.Date): s='TEXT'; k='date'
        elif isinstance(y,sa.Time): s='TEXT'; k='time'
        elif isinstance(y,sa.JSON): s='TEXT'; k='json'
        elif isinstance(y,sa.LargeBinary): s='BLOB'; k='blob'
        else: s='TEXT'; k='text'
        kinds[k]+=1
        l=f'    {q(c.name)} {s}'
        if pk==[c.name] and k=='int': l+=' PRIMARY KEY AUTOINCREMENT'
        else:
            if not c.nullable: l+=' NOT NULL'
            d=c.default.arg if c.default is not None and c.default.is_scalar else None
            if d is None and c.server_default is not None:
                d=str(getattr(c.server_default.arg,'text',c.server_default.arg)).strip("'"); 
                if k in('int','dec4','bool'): d={'true':1,'false':0}.get(d.lower(),d); d=float(d) if k=='dec4' else int(d)
                elif '(' in d or 'CURRENT' in d.upper(): d=None
            if d is not None and k!='json':
                if hasattr(d,'value'): d=d.value
                if k=='dec4': d=int(round(float(d)*10000))
                if k=='bool': d=int(bool(d))
                l+=' DEFAULT '+lit(d)
            if c.unique: l+=' UNIQUE'
        if t.name=='time_entries' and c.name=='start_time': L.append(('    work_date TEXT NOT NULL','date'))
        for fk in c.foreign_keys:
            l+=f' REFERENCES {q(fk.column.table.name)}({fk.column.name})'+(f' ON DELETE {fk.ondelete}' if fk.ondelete else '')
        if k=='bool': note=f' CHECK ({q(c.name)} IN (0,1))'
        L.append((l+note, '' if k in('int','text') else k))
    extra=[]
    if len(pk)>1 or (pk and not isinstance(t.c[pk[0]].type,sa.Integer)): extra.append(f'    PRIMARY KEY ({", ".join(map(q,pk))})')
    for u in t.constraints:
        if isinstance(u,sa.UniqueConstraint) and len(u.columns)>1: extra.append(f'    UNIQUE ({", ".join(q(c.name) for c in u.columns)})')
        if isinstance(u,sa.CheckConstraint) and u.sqltext is not None: extra.append(f'    -- old check: {" ".join(str(u.sqltext).split())}')
    ex=[e for e in extra if '--' not in e]; cm=[e for e in extra if '--' in e]
    body=[]; total=len(L)+len(ex)
    for i,(l,k) in enumerate(L): body.append(l+(',' if i<total-1 else '')+(f' -- {k}' if k else ''))
    for i,e in enumerate(ex): body.append(e+(',' if len(L)+i<total-1 else ''))
    s=f'CREATE TABLE {t.name} (\n'+'\n'.join(body+cm)+'\n) STRICT;\n'
    for ix in sorted(t.indexes,key=lambda i:i.name or ''):
        try: s+=f'CREATE {"UNIQUE " if ix.unique else ""}INDEX {ix.name} ON {t.name} ({", ".join(q(c.name) for c in ix.columns)});\n'
        except Exception as e: s+=f'-- index {ix.name}: {e}\n'
    out[a].append(s)
M=R/'crates/schema/migrations'
for a,v in out.items():
    (M/a).mkdir(parents=True,exist_ok=True)
    (M/a/'0001_start.sql').write_text('\n'.join(v),encoding='utf-8',newline='\n')
print(sum(map(len,out.values())),'tables in',len(out),'areas; no area for',skipped,dict(kinds))
print('left out',left); print('check the size',wide)
import sqlite3; c=sqlite3.connect(':memory:')
for a in sorted(out): c.executescript((M/a/'0001_start.sql').read_text(encoding='utf-8'))
n=c.execute("select count(*) from sqlite_master where type='table' and name not like 'sqlite_%'").fetchone()[0]; print('SQLite takes it:',n,'tables', c.execute('pragma foreign_key_check').fetchall()[:3])
have={(t,x[1]) for (t,) in c.execute("select name from sqlite_master where type='table'") for x in c.execute(f'pragma table_info("{t}")')}
miss=[r['function'] for r in fn if r['kind']=='data column' and tuple(r['function'].split('.',1)) not in have]; print('columns of the list that are missing:',len(miss),miss[:15])
