import io,contextlib
with contextlib.redirect_stdout(io.StringIO()): from t19 import *
for d in('land','sea','landaq','seaaq'):
    G,n=grid(d,6); M=worlds(0,6,.02,96,3,dict(W,ys=3.),{}); ix=lambda y:y+64
    g98=np.array([n[k] for k in G[:,:,ix(98)].ravel()]).reshape(192,192); grass=np.char.find(g98,'grass')>=0
    print(d,'grass at 98',int(grass.sum()),'columns with 99 on a path and 98 not',int((M[:,:,ix(99)]&~M[:,:,ix(98)]).sum()),'the same columns:',bool((grass==(M[:,:,ix(99)]&~M[:,:,ix(98)])).all()),'| columns with 99 and 98 on a path, 97 not',int((M[:,:,ix(99)]&M[:,:,ix(98)]&~M[:,:,ix(97)]).sum()),'98, 97 not 96',int((M[:,:,ix(99)]&M[:,:,ix(97)]&~M[:,:,ix(96)]).sum()),'| 98 cut, 99 not',int((~M[:,:,ix(99)]&M[:,:,ix(98)]).sum()))
# border
B=os.path.join(RUNS,'border','0'); S=0
def starts_(p,df=.1): 
    o=[]
    for cx in range(-24,24):
        for cz in range(-24,24):
            r=chunk_random(0,0,cx,cz)
            if r.next(24)/2**24<p: o.append((cx,cz))
    return o
st=starts_(.1); res={}
for f in sorted(os.listdir(B)):
    if not f.endswith('.npz'): continue
    z=np.load(os.path.join(B,f)); p=z['pos']; lowp=p[p[:,1]<100]; hi=p[p[:,1]>=100]; nm=[str(a) for a in z['biome_names']]; at={tuple(a):b for a,b in zip(z['biome_at'].tolist(),z['biome'])}
    F=dict(df=.1,th=2.,hrf=1.,ys=1.,rot=0.); t=[0,0,0,0]
    from order import one
    import order
    full=worlds(0,16,.1,50,1,F,{}); cut=np.zeros_like(full); cut[p[:,0]+256,p[:,2]+256,(p[:,1]%100)+64]=True
    print(f,nm,'blocks low',len(lowp),'high',len(hi),'| union of both against one world of all starts',diff(full,cut))
