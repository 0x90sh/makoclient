"""The model of one section on `single`, which was in no search."""
import sys; from sim1c import *; from t13 import DIR
for s in [int(a) for a in sys.argv[1:]]:
    st=starts(s,.2,26)
    for d,ws,ys in(('flat',1000,1.),('tall',1000,4.),('layers',1,8.),('layers3',3,8.)):
        W=set();n=0
        for cx,cz,x,z,r in st:
            r=copy.copy(r); u=r.float(); g=Random(r.long()); tab=table(g,ws); d1=g.next(24)/2**24; [g.next(1) for _ in range(6)]
            if g.int(4): a,b=DIR(u); n+=1; W.update(section(x+a,100,z+b,6.0,1.5*(.75+.25*d1)*ys,tab,-1))
        W={q for q in W if -384<=q[0]<384 and -384<=q[2]<384}; P=set(map(tuple,load(f'single-s{s}',s,d)[0].tolist())); print(s,d,'sections',n,'missing',len(P-W),'too many',len(W-P),'of',len(P),sorted(W-P)[:3])
