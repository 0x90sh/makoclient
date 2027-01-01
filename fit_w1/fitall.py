import sys,os,json,gzip,zipfile,collections
sys.path.insert(0,'.'); sys.path.insert(0,'tools/worldgen-oracle')
import oracle
W=os.environ['RUNNER_TEMP']+'/wg'
_,client=oracle.fetch_jars('1.21.11',W)
D={};T={}
import full2_lib_stub as F
with zipfile.ZipFile(client) as z:
    for n in z.namelist():
        if n.startswith('data/minecraft/worldgen/structure/ruined'): D[n]=json.loads(z.read(n))
        if n.startswith('data/minecraft/structure/ruined_portal/'):
            t=oracle.read_nbt(gzip.decompress(z.read(n))); pal=t['palette']
            D[n]={'size':t['size']}
            T['minecraft:'+n[len('data/minecraft/structure/'):-4]]={tuple(b['pos']):(b['nbt'].get('final_state') if 'jigsaw' in pal[b['state']]['Name'] else None) or oracle.state_string(pal[b['state']]) for b in t['blocks']}
            for b in t['blocks']:
                if 'jigsaw' in pal[b['state']]['Name']: F.JIG.append(('minecraft:'+n[len('data/minecraft/structure/'):-4],tuple(b['pos']),b['nbt'].get('final_state')))
os.makedirs('data',exist_ok=True); json.dump(D,open('data/data.json','w'))
import portal
from spread import *
from portal import unlocal
import full2_lib as G
G.JIG=F.JIG
F=G
F.T=T
F.main()
