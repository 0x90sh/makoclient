import collections,sys; from order import *
def grid(job,d,R_,low=-64,H=384):
    f=np.load(os.path.join(RUNS,job,'0',d+'.npz')); p,s=f['pos'],f['state']; n=[str(a).replace('minecraft:','').split('[')[0] for a in f['names']]; G=np.full((R_*32,R_*32,H),255,np.uint8); G[p[:,0]+R_*16,p[:,2]+R_*16,p[:,1]-low]=s; return G,n+['?']*(255-len(n))+['stone']
if __name__=='__main__':
    print('--- edges')
    for nm,low,H in (('flat',0,128),('deep',-128,256),('high',64,512)):
        for e,y in(('low',low),('top',low+H-1)):
            G,n=grid('edges',nm+e,8,low,H); C=G!=255; A=worlds(0,8,.02,y,3,dict(df=.3,th=4.,hrf=1.,rot=0.,ys=6.),{},low=low,H=H); A2=A.copy(); A2[:,:,:2]=False; A2[:,:,-7:]=False; Y=np.nonzero(C.any((0,1)))[0]+low; print(nm,e,'world',low,low+H-1,'cut from',Y.min(),'to',Y.max(),'with the rule',diff(A2,C))
    for y in(-14,-10,-6,-2,2,6,10,14):
        f=np.load(os.path.join(RUNS,'edges','0',f'biome{y}'.replace('-','m')+'.npz'))['pos']; print('biome changes at',y,'-> list of the','lower' if f[:,1].max()<100 else 'upper' if f[:,1].min()>100 else 'both','biome')
    print('--- skin')
    T=dict(df=.25,th=.5,hrf=2.,ys=.6,rot=0.); rows=[]
    for d in [a+str(i) for a in('marker','byheight','mycelium','podzol','coarse','grass2','buried','depth','nothing') for i in(0,1)]+[a+b for a in('wet110','wet99','wet98','dry') for b in('','lava')]:
        y=98 if d.startswith(('wet','dry')) else (99,97)[int(d[-1])]; G,n=grid('skin',d,8); M=worlds(0,8,.08,y,1,T,{}); c=collections.Counter()
        base={h:collections.Counter() for h in range(93,101)}
        for h in range(94,101):
            m=M[:,:,h+64]; v=G[:,:,h+64]; up=M[:,:,h+65]
            for a,k in zip(*np.unique(v[~m&~up],return_counts=True)): base[h][n[a]]+=int(k)
            for a,k in zip(*np.unique(v[~m&up],return_counts=True)): c[(h,'under a cut',n[a])]+=int(k)
            for a,k in zip(*np.unique(v[m],return_counts=True)): c[(h,'cut',n[a])]+=int(k)
        print(d,'| ground',{h:dict(b) for h,b in base.items() if h>=95},'\n      under a cut:',{h:{k[2]:v for k,v in c.items() if k[0]==h and k[1]=='under a cut'} for h in range(94,100) if any(k[0]==h and k[1]=='under a cut' for k in c)},'| cut is',{h:{k[2]:v for k,v in c.items() if k[0]==h and k[1]=='cut'} for h in range(95,101) if any(k[0]==h and k[1]=='cut' for k in c)})
