import sys
from model import *
D=sys.argv[1]
def spec(nm,seed,**k): return {**dict(erosion=const(0),depth=const(0)),**{a:n(seed,f'{nm}_{b}',c,f,o,b=='preliminary') for a,(b,c,f,o) in k.items()}}
A=dict(flood=('floodedness',.3,1.,-5),spread=('spread',0,2.,-5),lava=('lava',0,1.,-6),erosion=('erosion',0,1.3,-6),depth=('depth',.5,1.5,-5),surface=('preliminary',80.,60.,-6))
B=dict(flood=('floodedness',0.,1.5,-4),spread=('spread',0,9.,-5),lava=('lava',0,1.,-5),erosion=('erosion',-.2,.5,-5),depth=('depth',.9,1.5,-5),surface=('preliminary',150.,80.,-5))
C=dict(flood=('floodedness',.3,1.5,-5),spread=('spread',0,5.,-2),lava=('lava',0,1.,-2),erosion=('erosion',0,1.,-5),depth=('depth',.8,1.5,-5),surface=('preliminary',-30.,50.,-5))
DD=dict(flood=('floodedness',.5,1.,-4),spread=('spread',0,5.,-2),lava=('lava',0,1.,-2),surface=('preliminary',-40.,50.,-6))
EE=dict(flood=('floodedness',.2,2.,-5),spread=('spread',0,12.,-1),lava=('lava',0,1.,-1),erosion=('erosion',-.2,1.,-4),depth=('depth',.9,1.5,-4),surface=('preliminary',-70.,60.,-4))
FF=dict(flood=('floodedness',0.,1.5,-5),spread=('spread',0,12.,-1),lava=('lava',0,1.,-1),erosion=('erosion',-.2,1.,-4),depth=('depth',.9,1.5,-4),surface=('preliminary',220.,120.,-5))
SEEDS=eval(sys.argv[2]) if len(sys.argv)>2 else (424242424242,-5,777777777777777)
for i,seed in enumerate(SEEDS):
    for nm,sea,k in (('ck_a',63,A),('ck_b',150,B),('ck_c',-20,C),('ck_d',-60,DD),('ck_e',-54,EE),('ck_f',230,FF)):
        if not os.path.exists(f'{D}/check{i}/{nm}.npz'): continue
        v,w,o,I,F,lev=world(f'{D}/check{i}/{nm}.npz',seed,sea,**spec(nm,seed,**k)); s=v==3; bad=~s&(v!=w); y=np.broadcast_to((np.arange(v.shape[0])+o[1])[:,None,None],v.shape)
        print(seed,nm,'blocks',v.size,'stone',int(s.sum()),'marker',int((v==1).sum()),'lava over -54',int(((v==2)&(y>=-54)).sum()),'WRONG',int(bad.sum()))
        if bad.any():
            q=np.argwhere(bad)[:6]; print('   ',[(int(a),int(b),int(c),int(v[a,b,c]),int(w[a,b,c]),F[I[a,b,c]].tolist(),int(lev[I[a,b,c]])) for a,b,c in q])
