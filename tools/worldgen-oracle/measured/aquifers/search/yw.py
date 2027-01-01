"""y window: blocks where the two windows name different centres, against the colours in four worlds."""
import sys
from lev2 import *; from ywnn import nn
D=sys.argv[1]; w={1:[0,0],2:[0,0]}
for X,Z in [(55,58),(78,36),(121,22),(31,47),(65,54)]:
    code=None
    for i in range(4):
        z=load(f'{D}/yw{i}.npz'); ch=z['chunks']; pal=[str(s).split(':')[1] for s in z['palette']]; v=np.zeros((448,80,80),np.int32)
        for n,c in enumerate(ch):
            a,b=c[0]-X+2,c[1]-Z+2
            if 0<=a<5 and 0<=b<5: v[:,b*16:b*16+16,a*16:a*16+16]=np.where(z['blocks'][n]==pal.index('glass'),1,np.where(z['blocks'][n]==pal.index('air'),0,100))
        code=(v<<(i*8)) if code is None else code|(v<<(i*8))
    x0,z0=(X-2)*16,(Z-2)*16; C,B=centres(SEED,x0,x0+80,-64,384,z0,z0+80); a={s:nn(C,np.array(B),x0,-64,z0,80,448,80,s) for s in (1,2)}
    I,Dd=nearest4(C,np.array(B),x0,-64,z0,80,448,80); own=I[...,0]; cc={}
    dif=((np.arange(448)-64)%12==10)[:,None,None]&(a[1]!=a[2])
    for y,zz,x in np.argwhere(dif):  # blocks with stone in one of the worlds cannot tell
        m=[]
        for s in (1,2):
            q=a[s][y,zz,x]
            if q not in cc:
                u,c=np.unique(code[(own==q)&((np.arange(448)-64)%12!=10)[:,None,None]],return_counts=True); cc[q]=int(u[c.argmax()]) if len(u) else -1
            m.append(cc[q])
        if m[0]==m[1] or -1 in m: continue
        if max((int(code[y,zz,x])>>(8*i))&255 for i in range(4))>=100: stone=globals().get('stone',0)+1; continue
        for s,q in zip((1,2),m): w[s][int(code[y,zz,x]!=q)]+=1
print('window s=1: right, wrong',w[1],' s=2:',w[2])
