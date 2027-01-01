import json,gzip,glob,base64,struct,collections
R='golden/'
G=[json.load(gzip.open(f)) for f in sorted(glob.glob(R+'**/*.structures.json.gz',recursive=True))]
class Box:
    def __init__(s,b,g):
        s.b=b; s.sx,s.sy,s.sz=(b[i+3]-b[i]+1 for i in range(3))
        raw=base64.b64decode(g['cells']); s.c=struct.unpack('<%dH'%(len(raw)//2),raw); s.p=g['palette']
    def at(s,x,y,z):
        b=s.b
        if not(b[0]<=x<=b[3] and b[1]<=y<=b[4] and b[2]<=z<=b[5]): return None
        return s.p[s.c[((y-b[1])*s.sz+z-b[2])*s.sx+x-b[0]]]
def samples(k=''):
    for g in G:
        for s in g['samples']:
            if k in s['id']: yield g['seed'],s,Box(s['box'],s['before']),Box(s['box'],s['after'])
