from sim1 import *
B=dict(hrf=3.0,ws=1000); K={'hrf2':dict(B,hrf=5.),'hrf3':dict(B,hrf=8.),'ys3':dict(B,ys=8.),'ws1':dict(B,ws=2)}
for s,d in((0,'hrf2'),(0,'ys3'),(1,'ws1'),(0,'hrf3'),(1,'hrf3')):
    st=starts(s,.08,14); P=set(map(tuple,load(f'discs-s{s}',s,d)[0].tolist())); tab={}
    for a in st:
        x,z,r=a[2],a[3],copy.copy(a[4]); W={q for q in world([a],**K[d],off=-1) if -192<=q[0]<192 and -192<=q[2]<192}; m=W-P
        if not m: continue
        t=2*math.pi*r.float(); mx,mz=x+math.cos(t),z+math.sin(t)
        for c in {(q[0]>>4,q[2]>>4) for q in W}:
            n=sum((q[0]>>4,q[2]>>4)==c for q in W); k=sum((q[0]>>4,q[2]>>4)==c for q in m); dist=math.hypot(c[0]*16+8-mx,c[1]*16+8-mz)
            tab.setdefault(('none cut' if k==n else 'part' if k else 'cut'),[]).append(round(dist,3))
            if d in('hrf2','ys3','ws1') and k: print(s,d,'chunk',c,'of',n,'missing',k,'dist %.3f'%dist,[q for q in m if (q[0]>>4,q[2]>>4)==c],'start',a[:4])
    print(s,d,{k:(min(v),max(v),len(v)) for k,v in tab.items()})
