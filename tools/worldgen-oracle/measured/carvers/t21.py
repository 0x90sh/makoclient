from order import *; import collections
B=os.path.join(RUNS,'border','0'); F=dict(df=.1,th=2.,hrf=1.,ys=1.,rot=0.)
def alone(cx,cz,y):
    G=np.zeros((1024,1024,40),bool); o=one(0,0,cx,cz,.1,y,1,F,{})
    return o
off=np.zeros((41,41),bool); L=np.zeros((400,3))
for f in('board','noise'):
    z=np.load(os.path.join(B,f+'.npz')); p=z['pos']; P=set(map(tuple,p.tolist())); nm=[str(a) for a in z['biome_names']]; at={tuple(a):b.reshape(4,4,4) for a,b in zip(z['biome_at'].tolist(),z['biome'])}
    got={}; both=0; split=0; W=set()
    for cx in range(-24,24):
        for cz in range(-24,24):
            s={}
            for y in(50,150):
                o=one(0,0,cx,cz,.1,y,1,F,{})
                if o is None: break
                x,yy,zz,t,v,w,d,n,hr=o; x0,z0=cx*16-32,cz*16-32; G=np.zeros((80,80,384),bool)
                path(G,x0,z0,-64,x,y,zz,t,0.,w,d,n,2.,hr,1.,1.,0.,1,3,1,off,PD,YD,SIN,L,8)
                q=np.argwhere(G)+np.array([x0,z0,-64]); q=q[(abs(q[:,0]+.5)<256)&(abs(q[:,1]+.5)<256)]; s[y]={(int(a),int(c),int(b)) for a,b,c in q}
            if not s or not s[50]: continue
            a=len(s[50]&P)/len(s[50]); b=len(s[150]&P)/max(len(s[150]),1)
            k='cool' if a==1 and b<1 else 'warm' if b==1 and a<1 else '?'; got[(cx,cz)]=k
            if k=='cool': W|=s[50]
            if k=='warm': W|=s[150]
    print(f,collections.Counter(got.values()),'blocks not explained',len(P-W),'too many',len(W-P),'of',len(P))
    ins={k:v for k,v in got.items() if v!='?' and -16<=k[0]<16 and -16<=k[1]<16}; r=[]
    for sy in(-1,0,1):
        for c in np.ndindex(4,4,4): r.append((sum(nm[at[(k[0],sy,k[1])][c]]!=v for k,v in ins.items()),'cell x %d z %d y %d'%(c[2]*4,c[1]*4,sy*16+c[0]*4)))
    r.sort(); print('  starts inside',len(ins),'wrong biome by cell, best',r[:5],'... worst',r[-1]); mixed=sum(len(set(at[(k[0],0,k[1])][0].ravel().tolist()))>1 for k in ins); print('  starts in chunks with two biomes at y 0:',mixed)
    if f=='noise':
        t=collections.defaultdict(list); [t[c.rsplit(' y',1)[0]].append(w) for w,c in r]; print('  wrong by cell, any height:',{k:(min(v),max(v)) for k,v in sorted(t.items(),key=lambda q:min(q[1]))})
