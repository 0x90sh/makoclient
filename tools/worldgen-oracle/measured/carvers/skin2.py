"""skin2: what the surface rule is told, with the rule of S17; seed 1 was in no search about the surface."""
from skin import *
T=dict(df=.25,th=.5,hrf=2.,ys=.6,rot=0.)
for s in(0,1):
    for d in('ceiling','wet110','wet110lava','wet99','wet99lava','wet98','wet98lava','dry','drylava'):
        G,n=grid('skin2',d,8) if s==0 else (None,None)
        if s: 
            f=np.load(os.path.join(RUNS,'skin2','1',d+'.npz')); p,q=f['pos'],f['state']; n=[str(a).replace('minecraft:','').split('[')[0] for a in f['names']]; G=np.full((256,256,384),255,np.uint8); G[p[:,0]+128,p[:,2]+128,p[:,1]+64]=q; n=n+['?']*(255-len(n))+['stone']
        A=run(flat('grass_block'),lambda y:C['gold_block'],98,s=s); made=A==C['gold_block']; m=np.array([C.get(a,99) for a in n],np.uint8)[G]
        print(s,d,'changed blocks',int(made.sum()),{h:{n[a]:int(k) for a,k in zip(*np.unique(G[:,:,h+64][made[:,:,h+64]],return_counts=True))} for h in(98,97,96) if made[:,:,h+64].any()},'| elsewhere: grass or dirt by ticks',int(((A!=m)&~made&np.isin(A,(2,3))&np.isin(m,(2,3))).sum()),'other',int(((A!=m)&~made&~(np.isin(A,(2,3))&np.isin(m,(2,3)))).sum()),flush=True)
