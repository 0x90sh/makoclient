import csv,math,numpy as np
from turn import out
R=[r for r in csv.DictReader(open(out+r'\c6-size-along.csv'))]
X={'(k-1)/n':lambda k,n:(k-1)/n,'k/n':lambda k,n:k/n,'(k-1)/(n-1)':lambda k,n:(k-1)/(n-1)}
F={'tent':lambda x:1-abs(1-2*x),'parabola':lambda x:4*x*(1-x),'sin':lambda x:math.sin(math.pi*x),'sin^2':lambda x:math.sin(math.pi*x)**2,'sqrt sin':lambda x:max(math.sin(math.pi*x),0)**.5,'sqrt parabola':lambda x:max(4*x*(1-x),0)**.5}
for xn,x in X.items():
    for fn,f in F.items():
        m=0;ok=0
        for r in R:
            lo,hi=sorted((float(r['half_width_above']),float(r['half_width_below']))); v=1.5+float(r['thickness'])*f(x(int(r['section']),int(r['sections']))); e=max(lo-v,v-hi,0); m=max(m,e); ok+=e<.0015
        print(fn,'of',xn,'rows that fit',ok,'of',len(R),'largest miss %.3f'%m)
