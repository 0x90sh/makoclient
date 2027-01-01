import copy; from t11 import *; from e1d import path
J=[]
for s in(0,1):
    if not os.path.exists(R+rf'\discs-s{s}'): continue
    st=starts(s,.08,14); P={d:load(f'discs-s{s}',s,d)[0] for d in D}
    for i,(cx,cz,x,z,r) in enumerate(st):
        if max(abs(x),abs(z))>170 or near(st,i)<30: continue
        u,g=path(copy.copy(r)); L=[]
        for d in D:
            if d in('df0','rot0','rot1','rot2','rot3'): continue
            q=P[d]; q=q[(abs(q[:,0]-x)<15)&(abs(q[:,2]-z)<15)]-np.array([x,100,z])
            for y in sorted(set(q[:,1].tolist())):
                a,o=layer(q,y); L.append((d,y,a+.5,o+.5))
        if L: J.append((s,cx,cz,2*np.pi*u,L,g))
print('paths',len(J),'layers',sum(len(j[4]) for j in J))
def ok(a,o,c): return ((a-c)**2).sum(1).max()<((o-c)**2).sum(1).min()
if __name__=='__main__':
    res=[]
    for l in np.arange(.5,1.51,.05):
        for e in np.arange(-.3,.301,.02):
            n=0
            for s,cx,cz,t,L,g in J:
                c=l*np.array([np.cos(t+e),np.sin(t+e)]); n+=sum(ok(a,o,c) for _,_,a,o in L)
            res.append((n,round(float(l),2),round(float(e),2)))
    res.sort(reverse=True); print(res[:8])
    for s,cx,cz,t,L,g in J:
        c=np.array([np.cos(t),np.sin(t)]); b=[(d,y) for d,y,a,o in L if not ok(a,o,c)]
        if b: print(s,cx,cz,len(L),'wrong at 1, 0:',b[:12])
