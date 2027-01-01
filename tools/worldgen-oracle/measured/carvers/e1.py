import numpy as np,csv
from s2 import LISTS,LOW; from rule import *; from lib import *
c=(61234,-70311); E=[];F=[]
for s in(0,1):
    k,m=LISTS[0]; P=set(map(tuple,load('states_far',s,f's{k}_{m}')[0]))
    for cx in range(c[0]-7,c[0]+7):
        for cz in range(c[1]-7,c[1]+7):
            r=chunk_random(s,0,cx,cz); r.next(1); x=cx*16+r.int(16); y=LOW+r.int(k)*(m+6); y+=r.int(m); z=cz*16+r.int(16)
            hit=any((x+i,y+h,z+j) in P for i in range(-4,5) for j in range(-4,5) for h in range(-2,3))
            v=[r.next(31) for _ in range(20000)]; (F if hit else E).append(v)
E=np.array(E);F=np.array(F); print('empty',len(E),'marked',len(F))
def val(v,n): return (v*n)>>31 if n&-n==n else v%n
# a draw with one value of nextInt(n) in every empty chunk
for n in range(2,17):
    for k in range(20000):
        q=val(E[:,k],n)
        if (q==q[0]).all(): print('all empty chunks: draw',k+1,f'nextInt({n}) =',q[0],'| the same in',int((val(F[:,k],n)==q[0]).sum()),'marked ones of',len(F))
# a draw as a fraction that keeps to one side
for k in range(20000):
    u=E[:,k]/2**31; 
    if u.max()<.55 or u.min()>.45: print('draw',k+1,'fraction in empty chunks',round(u.min(),3),round(u.max(),3))
