import numpy as np, collections
from s2 import LISTS,LOW; from rule import *; from lib import *
c=(61234,-70311)
for s in(0,1):
    miss=collections.Counter(); orphan=0; blocks=0
    for k,m in LISTS:
        p=load('states_far',s,f's{k}_{m}')[0]; P=set(map(tuple,p)); near=set()
        for cx in range(c[0]-9,c[0]+9):
            for cz in range(c[1]-9,c[1]+9):
                r=chunk_random(s,0,cx,cz); r.next(1); x=cx*16+r.int(16); y=LOW+r.int(k)*(m+6); y+=r.int(m); z=cz*16+r.int(16)
                box=[(x+i,y+h,z+j) for i in range(-9,10) for j in range(-9,10) for h in range(-4,5)]
                near.update(box)
                if abs(cx-c[0]+.5)<7 and abs(cz-c[1]+.5)<7 and not any(b in P for b in box if abs(b[0]-x)<5 and abs(b[2]-z)<5): miss[(cx,cz)]+=1
        blocks+=len(p); orphan+=sum(tuple(q) not in near for q in p)
    print(s,'cut blocks',blocks,'not near any start',orphan,'| empty chunks',len(miss),'of 196, times seen empty',collections.Counter(miss.values()))
