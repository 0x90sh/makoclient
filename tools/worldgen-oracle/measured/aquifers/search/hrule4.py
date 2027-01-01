"""x alone: every whole m up to 2^26 (both signs). Then where it wraps, and how x, y and z join. Then every block recorded."""
import sys
sys.argv=[sys.argv[0],'../run1/aquifer-first-53185743101/w1']
from r1 import *
import csv, itertools
f0=Java(SEED).long(); T=[(Java(f0^(jhash(f'mako:r{i}')&M64)).long()^A)&M48 for i in range(10)]
R=[((int(r['x']),int(r['y']),int(r['z'])),[int(r[f'draw_r{i}']) for i in range(10)]) for r in csv.DictReader(open('r1_h48.csv'))]
AA,BB,MZ=42317861,11,116129781
Tn=np.array(T,np.uint64); mul=np.uint64(A); m48=np.uint64(M48)
def fits(l,u):  # l uint64 array, u draws
    h=((l*l*np.uint64(AA)+l*np.uint64(BB))>>np.uint64(16))&m48; ok=np.ones(len(l),bool)
    for t,v in zip(Tn,u): ok&=(((((h^t)*mul)+np.uint64(11))&m48)>>np.uint64(40))==np.uint64(v)
    return ok
m=np.arange(-(1<<26),1<<26,dtype=np.int64)
for p,u in R:
    if p[1]==0 and p[2]==0 and 0<abs(p[0])<32 and len(m): m=m[fits((m*p[0]).astype(np.uint64),u)]
print('x: m that explain |x|<32:',m.tolist())
def i32(v): v=(v+(1<<31))%(1<<32)-(1<<31); return v
for mx in m.tolist():
    for wrap,f in (('none',lambda v:v),('signed 32',i32),('unsigned 32',lambda v:v&0xffffffff)):
        ax=[(p,u) for p,u in R if p[1]==0 and p[2]==0]
        print('  m',mx,'wrap',wrap,'right',sum(bool(fits(np.array([f(mx*p[0])&M64],np.uint64),u)[0]) for p,u in ax),'of',len(ax))
    mx32=lambda x:i32(mx*x)
    ops={'xor':lambda a,b:a^b,'plus':lambda a,b:(a+b)&M64,'or':lambda a,b:a|b}
    for (n1,o1),(n2,o2),order,zw in itertools.product(ops.items(),ops.items(),itertools.permutations(range(3)),('z 64','z 32')):
        c=0
        for p,u in R:
            v=[mx32(p[0])&M64,p[1]&M64,(MZ*p[2] if zw=='z 64' else i32(MZ*p[2]))&M64]; a,b,d=[v[i] for i in order]
            c+=bool(fits(np.array([o2(o1(a,b),d)],np.uint64),u)[0])
        if c>0.9*len(R): print('  join',[ 'xyz'[i] for i in order],n1,n2,zw,c,'of',len(R))
    tot=bad=0
    for i in range(10):
        ch,k=table(f'r1_legacy_{i}'); y=np.arange(-64,192)[:,None,None]
        for n,c in enumerate(ch):
            x=int(c[0])*16+np.arange(16)[None,None,:]; z=int(c[1])*16+np.arange(16)[None,:,None]
            l=(((mx*x+(1<<31))%(1<<32)-(1<<31))^(MZ*z)^y).astype(np.uint64)
            h=((l*l*np.uint64(AA)+l*np.uint64(BB))>>np.uint64(16))&m48
            d=(((h^Tn[i])*mul+np.uint64(11))&m48)>>np.uint64(40)
            bad+=int((d!=k[n]).sum()); tot+=d.size
    print('all recorded blocks: wrong',bad,'of',tot)
