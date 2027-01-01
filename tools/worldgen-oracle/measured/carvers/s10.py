"""Where 32-bit numbers come in: every combination, against all blocks of worlds with one section."""
import itertools; from sim1c import *; from t13 import DIR
f=np.float32
def sec(x,y,z,Rh,V,w2,out,order,ecast):
    for dy in range(math.floor(-V),math.floor(V)+2):
        h=(dy-.5)/V; q=w2[min(max(y+dy+63,0),383)]
        X,Z=np.meshgrid(np.arange(math.floor(x-Rh)-1,math.ceil(x+Rh)+2),np.arange(math.floor(z-Rh)-1,math.ceil(z+Rh)+2))
        a=(X+.5-x)/Rh; b=(Z+.5-z)/Rh; v=(a*a+b*b)*q+h*h/6
        m=v<1; out.update((int(i),y+dy,int(j)) for i,j in zip(X[m],Z[m]))
def go(job,s,d,ws,ys,hrf,p,R_,opts):
    P=set(map(tuple,load(job,s,d)[0].tolist())); res={}
    pre=[]
    for cx,cz,x,z,r in starts(s,p,R_+2):
        r=copy.copy(r); u=r.float(); g=Random(r.long()); t=[]
        for h in range(384):
            if h==0 or g.int(ws)==0: e=(g.next(24)/2**24,g.next(24)/2**24)
            t.append(e)
        d1=g.next(24)/2**24; [g.next(1) for _ in range(6)]
        if g.int(4): pre.append((x,z,DIR(u),t,d1))
    for T32,sq,V32,R32 in opts:
        W=set()
        for x,z,(a,b),t,d1 in pre:
            A=np.array([e[0] for e in t]); B=np.array([e[1] for e in t])
            w=(f(1)+A.astype(f)*B.astype(f)) if T32 else 1+A*B
            w2=(w*w).astype(float) if sq=='in kind' else w.astype(float)**2
            v=float(f(f(1)-f(.25))) ; fac=(f(.75)+f(d1)*f(.25)) if V32 else .75+.25*d1
            V=float(f(f(1.5*ys)*fac)) if V32 else 1.5*ys*float(fac); Rh=float(f(1.5*hrf))
            sec(x+a,100,z+b,Rh,V,w2,W,0,0)
        L=R_*16; W={q for q in W if -L<=q[0]<L and -L<=q[2]<L}; res[(T32,sq,V32)]=(len(P-W),len(W-P)); 
    print(job,d,res,flush=True)
if __name__=='__main__':
    O=[(a,b,c,1) for a in(0,1) for b in(('in kind','64') if a else('64',)) for c in(0,1)]
    go('single-s0',0,'layers3',3,8.,4.,.2,24,O)
