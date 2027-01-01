from turn import *; import itertools
def setup(dim,n,ws=1,p=.01,R_=16):
    o=[]
    for s in(0,1):
        P=np.load(os.path.join(r'E:\mako\tmp\wave1\carvers\runs',f'fields-s{s}',str(s),dim+'.npz'))['pos']; P=P[(P[:,1]>=100)&(P[:,1]<=101)]
        g=np.zeros((R_*32+400,)*2,bool); q=P[P[:,1]==100]; g[q[:,0]+R_*16+200,q[:,2]+R_*16+200]=True
        for a in paths(s,p,R_+6,ws,n): 
            if all(-R_*16-10<v<R_*16+10 for v in a[2:4]): o.append((g,a))
    return o
def score(O,n,kap,tr=(4,5,6),c=.2,R_=16):
    hit=tot=0
    for g,(cx,cz,x,z,u,t,d) in O:
        th=2*np.pi*u; T=0.; d=np.asarray(d[:n]); new=.2*(d[:,tr[0]]-d[:,tr[1]])*d[:,tr[2]]; new[0]=.2*(d[0,4]-d[0,5])*d[0,6]
        px,pz=float(x),float(z)
        for i in range(n):
            px+=math.cos(th); pz+=math.sin(th); th+=T; T=kap*T+new[i]
            if d[i,7]<.25: continue
            a,b=int(math.floor(px))+R_*16+200,int(math.floor(pz))+R_*16+200
            if not(200<=a<200+R_*32 and 200<=b<200+R_*32): continue
            tot+=1; hit+=g[a,b]
    return hit,tot
if __name__=='__main__':
    for dim,n in(('df0',27),('df1',55),('base',105)):
        O=setup(dim,n); r=sorted(((score(O,n,k)[0],round(float(k),2)) for k in np.arange(0,1.201,.01)),reverse=True); print(dim,len(O),'paths, visible',score(O,n,.5)[1],'best kappa',r[:6],flush=True)
    O=setup('df1',55); r=[]
    for tr in itertools.permutations(range(8),3):
        if tr[0]<tr[1]:
            for k in(0,.25,.5,.6,.7,.8,.9): r.append((score(O,55,k,tr)[0],k,tuple(i+1 for i in tr)))
    r.sort(reverse=True); print('other triples',r[:5])
