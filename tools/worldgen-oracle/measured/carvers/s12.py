from core import *; import time
B=real('sections-s0',0,'n4',24); st=paths(0,.3,26,1000,8); r=[]; t=time.time()
def go(pd,n=4): return diff(world(st,24,n,th=1.,hrf=4.,ys=2.,reach=3,pd=np.array(pd)),B)[:2]
for k in np.arange(0,1.21,.1):
    for m in np.arange(0,1.21,.1):
        q=go([1,2,3,k,m,1,.1]); r.append((sum(q),q,round(float(k),2),round(float(m),2)))
    if k==0: print(time.time()-t,flush=True)
r.sort(); print('wrong, (missing, too many), stays of the turn, stays of the rotation'); [print(q) for q in r[:12]]
