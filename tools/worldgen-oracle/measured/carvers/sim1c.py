from sim1 import *
B=dict(hrf=3.0,ws=1000); K={'hrf2':dict(B,hrf=5.),'ys3':dict(B,ys=8.),'ws1':dict(B,ws=2)}
f=np.float32
S=[math.sin(i*math.pi*2/65536) for i in range(65536)]
def d_exact(u): t=2*math.pi*u; return math.cos(t),math.sin(t)
def d_f32(u): t=float(f(f(u)*f(2*math.pi))); return float(f(math.cos(t))),float(f(math.sin(t)))
def table_dir(n,rnd,shift):
    T=[math.sin(i*math.pi*2/n) for i in range(n)]
    def g(u):
        t=float(f(f(u)*f(2*math.pi))); k=t*n/(2*math.pi); i=int(k+rnd); j=int(k+n/4+rnd)
        return T[(j+shift)%n],T[(i+shift)%n]
    return g
if __name__=='__main__':
    V={'exact':d_exact,'32-bit':d_f32}
    for n in(360,1024,4096,16384,65536,262144):
        for rnd in(0.,.5): V[f'table of {n}, '+('rounded' if rnd else 'cut')]=table_dir(n,rnd,0)
    tot={k:[0,0,0] for k in V}
    for s in(0,1):
        st=starts(s,.08,14)
        for d in('hrf2','ys3','ws1','base','ys2','hrf1','ws0','ws2','ws3','ys1'):
            k={'base':B,'ys2':dict(B,ys=4.),'hrf1':dict(B,hrf=2.),'ws0':dict(B,ws=1),'ws2':dict(B,ws=3),'ws3':dict(B,ws=5),'ys1':dict(B,ys=2.)}.get(d) or K[d]
            P=set(map(tuple,load(f'discs-s{s}',s,d)[0].tolist()))
            pre=[]
            for cx,cz,x,z,r in st:
                r=copy.copy(r); u=r.float(); g=Random(r.long()); tab=table(g,k['ws']); d1=g.next(24)/2**24; [g.next(1) for _ in range(6)]
                if g.int(4): pre.append((x,z,u,tab,d1))
            for name,fn in V.items():
                W=set()
                for x,z,u,tab,d1 in pre:
                    a,b=fn(u); W.update(section(x+a,100,z+b,1.5*k.get('hrf',1),1.5*(.75+.25*d1)*k.get('ys',1),tab,-1))
                W={q for q in W if -192<=q[0]<192 and -192<=q[2]<192}; tot[name][0]+=len(P-W); tot[name][1]+=len(W-P); tot[name][2]+=len(P)
    for k,v in tot.items(): print(k,'missing %d, too many %d of %d'%tuple(v))
