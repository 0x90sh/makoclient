import sys; sys.path.insert(0,r'E:\mako\fresh\carvers\tools\worldgen-oracle\measured\carvers')
from order import *; from make_probes import BANDS; import collections
W=dict(df=.3,th=4.,hrf=1.,rot=0.)
def load_(d): f=np.load(os.path.join(RUNS,'contents','0',d+'.npz')); return f['pos'],f['state'],[str(n) for n in f['names']]
def grid(d,R_):
    p,s,n=load_(d); G=np.full((R_*32,R_*32,384),255,np.uint8); G[p[:,0]+R_*16,p[:,2]+R_*16,p[:,1]+64]=s; return G,n
# bands
G,n=grid('bands',6); M=worlds(0,6,.03,94,3,dict(W,ys=16.),{}); rows=[]
print('bands: cut expected',int(M.sum()))
for i,b in enumerate(BANDS):
    c=collections.Counter()
    for y in(60+2*i,61+2*i):
        v,k=np.unique(G[:,:,y+64][M[:,:,y+64]],return_counts=True); c.update({('stone' if a==255 else n[a]):int(m) for a,m in zip(v,k)})
        o,k2=np.unique(G[:,:,y+64][~M[:,:,y+64]],return_counts=True); other={('stone' if a==255 else n[a]):int(m) for a,m in zip(o,k2)}
    rows.append((b,dict(c),other)); print(b,'| where a path cuts:',dict(c),'| elsewhere:',other)
with open(r'E:\mako\notes\wave1\sources-carvers\tables\c7-bands.csv','w') as f: f.write('block,found where a path cuts,found elsewhere\n'); f.writelines('%s,"%s","%s"\n'%r for r in rows)
