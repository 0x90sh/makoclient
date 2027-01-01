from t17 import *; import zipfile,json
j=zipfile.ZipFile(os.path.expandvars(r'%APPDATA%\.minecraft\versions\1.21.11\1.21.11.jar'))
def tag(t):
    o=set()
    for v in json.loads(j.read(f'data/minecraft/tags/block/{t}.json'))['values']: o|=tag(v[11:]) if v.startswith('#') else {v[10:]}
    return o
g=tag('overworld_carver_replaceables'); cut={b for b,c,o in rows if set(c)=={'minecraft:air'}}; print('cut but not in the tag',[b for b in cut if b not in g],'in the tag but not cut',[b for b in BANDS if b in g and b not in cut],flush=True)
for b,y0 in(('grass_block',66),('mycelium',70)):
    q=np.argwhere((G[:,:,y0+64:y0+66]==n.index('minecraft:dirt'))&~M[:,:,y0+64:y0+66]); print(b,'turned to dirt',len(q),'of them with a cut block directly above, or beside',sum(M[a,c,y0+64+e+1] for a,c,e in q),sum(M[max(a-1,0):a+2,max(c-1,0):c+2,y0+64+e].any() for a,c,e in q),'layers',collections.Counter((q[:,2]+y0).tolist()))
print('--- lava and edges')
for d,lv in (('lava95',95),('lava100',100),('lava101',101),('lavabottom',96),('lavatop',99)):
    G2,n2=grid(d,8); A=worlds(0,8,.02,100,3,dict(W,ys=3.),{}); C=G2!=255; c={y-64:{n2[a]:int(k) for a,k in zip(*np.unique(G2[:,:,y][C[:,:,y]],return_counts=True))} for y in range(384) if C[:,:,y].any()}
    lava=[y for y,v in c.items() if any('lava' in k for k in v)]; air=[y for y,v in c.items() if any('air' in k for k in v)]; print(d,lv,'cut set',diff(A,C),'kinds',n2,'lava from',min(lava,default=None),'to',max(lava,default=None),'air from',min(air,default=None),flush=True)
for y in(-64,-63,-61,-56,312,317,318,319):
    G2,n2=grid(f'edge{y}'.replace('-','m'),8); C=G2!=255; A=worlds(0,8,.02,y,3,dict(W,ys=3.),{}); Y=np.nonzero(C.any((0,1)))[0]-64; YA=np.nonzero(A.any((0,1)))[0]-64; X=A&~C; print('start at',y,diff(A,C),'cut from',Y.min(),'to',Y.max(),'expected',YA.min(),YA.max(),'layers that are too many',sorted(set((np.nonzero(X.any((0,1)))[0]-64).tolist())),n2,flush=True)
