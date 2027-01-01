import sys,copy,csv,itertools,numpy as np
from scipy.optimize import linprog
H={'hrf0':1,'hrf1':2,'base':3,'hrf2':5,'hrf3':8}
def ab(pts):
    """bounds of a, b and points of the polygon lo < a - b y^2 < hi"""
    A=[];B=[]
    for y,lo,hi in pts: A+= [[-1,y*y],[1,-y*y]]; B+=[-lo,hi]
    out=[]
    for c in((1,0),(-1,0),(0,1),(0,-1)):
        r=linprog(c,A_ub=A,b_ub=B,bounds=[(0,None)]*2); 
        if r.status: return None
        out.append(r.x)
    # the ratio a / b: on the corners of the polygon
    V=[]
    for (p,q),(r_,s_) in itertools.combinations(list(zip(A,B)),2):
        d=p[0]*r_[1]-p[1]*r_[0]
        if abs(d)<1e-12: continue
        x=(q*r_[1]-p[1]*s_)/d; z=(p[0]*s_-q*r_[0])/d
        if all(u[0]*x+u[1]*z<=w+1e-9 for u,w in zip(A,B)): V.append((x,z))
    V=np.array(V); return V[:,0].min(),V[:,0].max(),V[:,1].min(),V[:,1].max(),(V[:,0]/V[:,1]).min(),(V[:,0]/V[:,1]).max()
def line(X,lo,hi):
    """is there c with lo <= X c <= hi for all rows; gives the slack (relative) of the best"""
    n=X.shape[1]; w=(hi-lo)/2; m=(hi+lo)/2
    A=np.vstack([np.c_[X,-w],np.c_[-X,-w]]); b=np.r_[m,-m]
    r=linprog([0]*n+[1],A_ub=A,b_ub=b,bounds=[(None,None)]*n+[(0,None)]); return (r.x[-1],r.x[:-1]) if r.status==0 else (9e9,None)
TR={'x':lambda v:v,'sqrt':np.sqrt,'1/x':lambda v:1/v,'1/sqrt':lambda v:1/np.sqrt(v)}
def search(T,U,names,top=5):
    for t,(lo,hi) in T.items():
        for tn,f in TR.items():
            l,h=np.minimum(f(lo),f(hi)),np.maximum(f(lo),f(hi)); res=[]; o=np.ones(len(l)); k=len(names)
            for i in range(k): res.append(line(np.c_[o,U[:,i]],l,h)+((names[i],),))
            for i in range(k):
                for j in range(i,k):
                    res.append(line(np.c_[o,U[:,i]*U[:,j]],l,h)+((names[i]+'*'+names[j],),))
                    if i<j: res.append(line(np.c_[o,U[:,i]-U[:,j]],l,h)+((names[i]+'-'+names[j],),)); 
            for i in range(k):
                for j in range(i+1,k): res.append(line(np.c_[o,U[:,i],U[:,j],U[:,i]*U[:,j]],l,h)+((f'(1,{names[i]})(1,{names[j]})',),))
            res.sort(key=lambda q:q[0]); print(t,tn,'| worst miss in half intervals (1 = fits):',[(round(float(q[0]),2),q[2][0],[round(float(c),4) for c in q[1]]) for q in res[:top] if q[1] is not None])
if __name__=='__main__':
    from s7 import J
    rows=list(csv.DictReader(open(r'E:\mako\notes\wave1\sources-carvers\tables\c6-radii.csv'))); P={}
    for r in rows:
        if r['setting'] in H and float(r['radius_sq_above'])<float(r['radius_sq_below']):
            f=H[r['setting']]**2; P.setdefault((int(r['seed']),int(r['cx']),int(r['cz'])),[]).append((int(r['dy'])-.5,float(r['radius_sq_above'])/f,float(r['radius_sq_below'])/f))
    U=[];V=[]
    for s,cx,cz,t,L,g in J:
        if (s,cx,cz) not in P: continue
        q=ab(P[(s,cx,cz)])
        if q is None: print('no a, b for',s,cx,cz); continue
        g=copy.copy(g); w=1000; fl=[g.next(24)/(1<<24) for _ in range(2)]; new=[]
        for h in range(1,384):
            if g.int(w)==0: new.append((h,g.float(),g.float()))
        d=[g.next(24)/(1<<24) for _ in range(8)]
        for h,x,y in new:
            if h<=100+64+3: fl=[x,y]
        print((s,cx,cz),[round(v,4) for v in q],'new widths at',[n[0]-64 for n in new]); U.append(fl+d); V.append(q)
    U=np.array(U);V=np.array(V); print(len(U),'paths')
    search({'a':(V[:,0],V[:,1]),'b':(V[:,2],V[:,3]),'a/b':(V[:,4],V[:,5])},U,['t1','t2']+[f'd{i}' for i in range(1,9)])
    print('--- single draws and products against sqrt(a/b)')
    l,h=np.sqrt(V[:,4]),np.sqrt(V[:,5]); o=np.ones(len(l)); names=['t1','t2']+[f'd{i}' for i in range(1,9)]
    q=[(line(np.c_[o,U[:,i]],l,h),names[i]) for i in range(10)]+[(line(np.c_[o,U[:,i]*U[:,j]],l,h),names[i]+'*'+names[j]) for i in range(10) for j in range(i,10)]
    q.sort(key=lambda z:z[0][0]); print([(round(float(z[0][0]),2),z[1],[round(float(c),4) for c in z[0][1]]) for z in q[:5]])
    def rng(X,l,h):
        out=[]
        for i in range(X.shape[1]):
            c=np.zeros(X.shape[1]); c[i]=1
            out.append(tuple(round(float(s*linprog(s*c,A_ub=np.vstack([X,-X]),b_ub=np.r_[h,-l],bounds=[(None,None)]*X.shape[1]).fun),4) for s in(1,-1)))
        return out
    print('1/sqrt(a) = c0 + c1 t1 t2, bounds of c0, c1:',rng(np.c_[o,U[:,0]*U[:,1]],1/np.sqrt(V[:,1]),1/np.sqrt(V[:,0])))
    print('sqrt(a/b) = c0 + c1 d1, bounds:',rng(np.c_[o,U[:,2]],l,h))
    print('squares c0^2, (c0+c1)^2:',[tuple(round(float(s*linprog([s,s*k],A_ub=np.vstack([np.c_[o,U[:,2]],-np.c_[o,U[:,2]]]),b_ub=np.r_[h,-l],bounds=[(None,None)]*2).fun)**2,3) for s in(1,-1)) for k in(0,1)])
