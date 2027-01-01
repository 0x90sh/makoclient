"""The two borders near the surface: a line with two ends, for every way to take the depth; then the switches by the sea level."""
import itertools
from readpos import *; from common import SEED; from surf13 import OFF
from scipy.optimize import linprog
def T(n): return np.load(f'st/{n}.npy').astype(np.int64)
def grad(y,y0,y1,a,b): u=np.clip((y-y0)/(y1-y0),0,1); return a+u*(b-a)
def surf(nm,t,base,f,o):
    if f==0: return np.full((13,len(t)),float(base))
    nz=one(SEED,f'{nm}_preliminary',o); return np.array([base+f*many(*nz,((t[:,0]+a)//4*4).astype(float),np.zeros(len(t)),((t[:,2]+b)//4*4).astype(float)) for a,b in OFF])
OWN=OFF.index((0,0))
def flood(nm,t,base,f,o):
    v=f*many(*one(SEED,f'{nm}_floodedness',o),*t[:,:3].T.astype(float)); return v+(base(t[:,1]) if callable(base) else base)
SPEC={'ln1':(lambda y:grad(y,244,308,.4,-.8),.03,-4,300,0,0),'ln2':(lambda y:grad(y,244,308,.8,-.3),.03,-4,300,0,0),'ln3':(lambda y:grad(y,244,308,.4,-.8),.15,-4,300,8.,-5),
      'ln4':(lambda y:grad(y,244,308,.8,-.3),.15,-4,300,8.,-5),'ln5':(0.,1.6,-5,300,60.,-5)}
def state(nm,sea=2031):
    t=T(nm); k=t[:,1]>-40; t=t[k]; c,f,o,b,fp,op=SPEC[nm]; v=flood(nm,t,c,f,o); P=surf(nm,t,b,fp,op); wet=(t[:,5]+t[:,6])>0; dry=t[:,7]>0
    L=np.minimum(40*np.floor_divide(t[:,1],40)+20,np.floor(P.min(0))).astype(int)
    S=wet&~dry&(t[:,3]>=L); E=~wet&(t[:,4]<L); M=wet&dry&(t[:,4]==L); odd=wet&dry&~M
    return t,v,P,S,E,M,odd
KIND={'own':lambda P:P[OWN],'own down':lambda P:np.floor(P[OWN]),'lowest':lambda P:P.min(0),'lowest down':lambda P:np.floor(P.min(0)),'highest':lambda P:P.max(0),'mean':lambda P:P.mean(0)}
def lines(names,kind,which,lo=4,hi=54):
    """LP over all worlds: widest gap of value = a + b d between the two sides."""
    A=[];b=[];n=0
    for nm in names:
        t,v,P,S,E,M,_=state(nm); d=KIND[kind](P)-t[:,1]; free=np.floor(P.min(0))-t[:,1]>=4; q=(d>=lo)&(d<=hi)&free
        under,over=(E,M|S) if which=='E|L' else (E|M,S)
        for x,y in zip(d[q&under],v[q&under]): A.append([-1,-x,1]); b.append(-y)
        for x,y in zip(d[q&over],v[q&over]): A.append([1,x,1]); b.append(y)
        n+=int((q&(under|over)).sum())
    A=np.array(A); b=np.array(b); r=linprog([0,0,-1],A_ub=A,b_ub=b,bounds=[(None,None),(None,None),(None,1)]); a,s,g=r.x; rng=''
    if g>=0:
        o=[]
        for c in ([1,-8,0],[1,56,0]): # value of the line at d = -8 and d = 56
            e=[linprog([k*z for z in c],A_ub=A*[1,1,0],b_ub=b,bounds=[(None,None)]*3).fun*k for k in (1,-1)]; o.append([round(z,5) for z in e])
        rng=f'value at d -8 in {o[0]}, at d 56 in {o[1]}'
    return f'{which} {kind:12s} n {n} gap {g:.5f} a {a:.5f} b {s:.6f} {rng}'
if __name__=='__main__':
    for nm in SPEC: t,v,P,S,E,M,odd=state(nm); print(nm,'S',S.sum(),'E',E.sum(),'L',M.sum(),'unclear',(~S&~E&~M&~odd).sum(),'another level',odd.sum(),t[odd][:3].tolist())
    print(lines(['ln1'],'own','E|L')); print(lines(['ln2'],'own','L|S'))
    for k in KIND:
        print(lines(['ln1','ln3','ln5'],k,'E|L')); print(lines(['ln2','ln4','ln5'],k,'L|S'))
