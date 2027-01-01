import random,time
from s2 import *
M=(1<<48)-1
random.seed(5)
def val(s,n): v=s>>17; return (n*v)>>31 if n&-n==n else v%n
for gap in(1,3,-2):
    got=0;extra=0;t=time.time()
    for _ in range(12):
        s=random.getrandbits(48); a,c=jump(gap); t2=(s*a+c)&M; r=[0,0]
        for k,m in LISTS:
            y=LOW+val(s,k)*(m+6)+val(t2,m); e=random.choice((0,1)); r+=[y-2+e,y+2]
        res=solve(r,[k for k in range(-8,9) if k]); got+=s in res[gap]; extra+=sum(map(len,res.values()))-1
    print(gap,got,'of 12, others',extra,round(time.time()-t,1),'s')
