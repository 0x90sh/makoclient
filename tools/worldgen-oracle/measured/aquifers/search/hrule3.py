"""Exact numbers. z: a from hrule2, b from long distances. y: all whole (A, B) that explain every y block. Then: is the line
along z and x the same square with a multiplied coordinate?"""
import csv
from fractions import Fraction as Fr
from common import *
from r1 import *
f0=Java(SEED).long(); T=[(Java(f0^(jhash(f'mako:r{i}')&M64)).long()^A)&M48 for i in range(10)]
H={}; U={}
class Fits:
    def __init__(s,p,c,u): s.c,s.u=c,u
    def __iter__(s): return iter(s.c)
    def __contains__(s,h): return all(((A_*(h^t)+11)&M48)>>40==u for t,u in zip(T,s.u))
A_=A
for r in csv.DictReader(open('r1_h48.csv')):
    p=int(r['x']),int(r['y']),int(r['z']); H[p]=Fits(p,[int(v,16) for v in r['h48_candidates'].split()],[int(r[f'draw_r{i}']) for i in range(10)])
cut=lambda f,s: (f&M64)>>s&M48
def s64(v): v&=M64; return v-(1<<64) if v>>63 else v
az=-1361170246294304387
Z=sorted((abs(z),z) for x,y,z in H if x==0 and y==0 and z)
best=None
for s in (16,17,18):
    a=az<<(s-16); lo=None
    est=None
    for m,z in Z:
        c=H[0,0,z]; v=((((min(c)+max(c))//2)<<s)-a*z*z)*(1 if z>0 else -1); mod=1<<(48+s)
        if est is None: est=Fr(v%mod); continue
        n=round((est*m-v)/mod); est=Fr(v+n*mod,m)
    b=round(est); err=max(1,(64<<s)//Z[-1][0]); ok=[q for q in range(b-4*err,b+4*err+1) if all(cut(a*z*z+q*z,s) in H[0,0,z] for _,z in Z)]
    print('z cut',s,'b candidates',ok)
    if s==16: bz=ok
# y
Y=[y for x,y,z in H if x==0 and z==0 and y]
import numpy as np
L=[(y,min(H[0,y,0])-(16 if len(H[0,y,0].c)>7 else 0),max(H[0,y,0])+1+(16 if len(H[0,y,0].c)>7 else 0)) for y in Y]
ylong=sorted(L,key=lambda t:-abs(t[0]))
sols=[]
A=np.arange(int(1270*65536),int(1310*65536),dtype=np.float64)/2
A=np.unique(np.floor(A)).astype(np.int64)
lo=np.full(len(A),-1e18); hi=np.full(len(A),1e18)
for y,c0,c1 in L:
    c0=c0-(1<<48) if c0>>47 else c0; c1=c1-(1<<48) if c1>>47 else c1
    p=(c0*65536-A.astype(float)*y*y)/y; q=(c1*65536-A.astype(float)*y*y)/y
    lo=np.maximum(lo,np.minimum(p,q)); hi=np.minimum(hi,np.maximum(p,q))
ok=lo<=hi; print('y: A with a possible B',ok.sum(), A[ok][:5],A[ok][-5:])
for a,l,h in zip(A[ok],lo[ok],hi[ok]):
    a=int(a)
    for b in range(int(np.ceil(l)),int(np.floor(h))+1):
        if all(cut(a*y*y+b*y,16) in H[0,y,0] for y in Y): sols.append((a,b))
print('y: (A,B) that explain all',len(Y),'blocks:',len(sols),sols[:10],'A',min(a for a,_ in sols),max(a for a,_ in sols),'B',min(b for _,b in sols),max(b for _,b in sols))
# z as the same square of m*z
hit=[]
for bzz in bz:
    for a,b in sols:
        if b&1: ms=[bzz*pow(b,-1,1<<64)&M64]
        elif b:
            t=(b&-b).bit_length()-1
            if t>6 or bzz%(1<<t): continue
            base=(bzz>>t)*pow(b>>t,-1,1<<(64-t))%(1<<(64-t)); ms=[base+(i<<(64-t)) for i in range(1<<t)]
        else: continue
        for m in ms:
            if (a*m*m-az)&M64==0: hit.append((a,b,s64(m)))
print('z: (A,B,m) with a_z = A m^2, b_z = B m:',hit)
import pickle; pickle.dump((sols,hit),open('h3.pkl','wb'))
