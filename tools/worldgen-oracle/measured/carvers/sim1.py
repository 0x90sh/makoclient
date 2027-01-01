"""One section for each start, compared with all blocks of a world."""
import math,copy,sys
import numpy as np
from lib import *; from rule import *; from t9 import starts
def table(g,w,H=384):
    t=np.empty(H); 
    for h in range(H):
        if h==0 or g.int(w)==0: f=1+g.next(24)/2**24*(g.next(24)/2**24)
        t[h]=f
    return t
def section(x,y,z,Rh,V,t,off,low=-64):
    out=[]
    for dy in range(math.floor(-V),math.floor(V)+2):
        h=dy-.5; w=t[min(max(y+dy-low+off,0),len(t)-1)]; e2=(1-h*h/(6*V*V))*Rh*Rh/w**2
        if e2<=0: continue
        r=math.sqrt(e2); X=np.arange(math.floor(x-r)-1,math.ceil(x+r)+1); Z=np.arange(math.floor(z-r)-1,math.ceil(z+r)+1)
        X,Z=np.meshgrid(X,Z); m=(X+.5-x)**2+(Z+.5-z)**2<e2
        out+=[(int(a),y+dy,int(b)) for a,b in zip(X[m],Z[m])]
    return out
def world(st,hrf=1,ys=1,vdf=1,ws=1,off=0,y=100):
    P=set()
    for cx,cz,x,z,r in st:
        r=copy.copy(r); t=2*math.pi*r.float(); g=Random(r.long()); tab=table(g,ws); d=[g.next(24)/2**24 for _ in range(7)]
        if g.int(4)==0: continue
        P.update(section(x+math.cos(t),y,z+math.sin(t),1.5*hrf,1.5*(.75+.25*d[0])*ys*vdf,tab,off))
    return P
if __name__=='__main__':
    B=dict(hrf=3.0,ws=1000)
    DD={'base':B}; 
    for f,vs in {'hrf':(1.,2.,5.,8.),'ys':(.5,2.,4.,8.),'vdf':(.5,2.,4.,8.),'ws':(1,2,3,5)}.items():
        for i,v in enumerate(vs): DD[f+str(i)]=dict(B,**{f:v})
    for s in(0,1):
        st=starts(s,.08,14)
        for off in range(-3,4):
            W=world(st,**DD['ws0'],off=off); W={q for q in W if -192<=q[0]<192 and -192<=q[2]<192}; P=set(map(tuple,load(f'discs-s{s}',s,'ws0')[0].tolist())); print('seed',s,'table entry',off,'missing',len(P-W),'too many',len(W-P),'of',len(P))
        for d,k in DD.items():
            W={q for q in world(st,**k,off=-1) if -192<=q[0]<192 and -192<=q[2]<192}; P=set(map(tuple,load(f'discs-s{s}',s,d)[0].tolist())); print('  ',d,'not ours',len(P-W),'too many',len(W-P),'of',len(P),end=';')
        print()
