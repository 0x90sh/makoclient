from s7 import *
for s,cx,cz,t,L,g in J:
    if (cx,cz)!=(4,-6): continue
    c=np.array([np.cos(t),np.sin(t)]); print('middle',c)
    for d,y,a,o in L:
        if d=='hrf3' and y==0:
            ra=((a-c)**2).sum(1); ro=((o-c)**2).sum(1); print('cut',len(a),'farthest',np.sort(ra)[-5:],'nearest uncut',np.sort(ro)[:12]); bad=o[ro<ra.max()]; print('uncut inside',sorted(map(tuple,(bad-.5+np.array([71,-93])).astype(int))))
            far=a[ra>ro.min()]; print('cut outside',len(far),sorted(map(tuple,(far-.5+np.array([71,-93])).astype(int)))[:40])
st=starts(1,.08,14); print([(a[0],a[1],a[2],a[3]) for a in st if abs(a[2]-71)<45 and abs(a[3]+93)<45])
