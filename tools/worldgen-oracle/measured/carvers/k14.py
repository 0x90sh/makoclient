import pickle,numpy as np; from lcg import *
O=[q for q in pickle.load(open('k13.pkl','rb')) if q[0] is not None]; em=np.array([q[0] for q in O]); F=(1<<64)-1
def sg(v): return v-(1<<32) if v>>31 else v
def val(v,n): return (v*n)>>31 if n&-n==n else v%n
def table(S,N):
    s=np.array(S,dtype=np.uint64); out=np.empty((len(S),N),np.int64)
    with np.errstate(over='ignore'):
        for i in range(N): s=(s*np.uint64(A)+np.uint64(C))&np.uint64(M); out[:,i]=(s>>np.uint64(17)).astype(np.int64)
    return out
res=[]
# draws are known to 31 bits; the lowest bit of a 32-bit draw is taken from the state, so the generator is run again
from rule import chunk_random
from k9 import *
def state(q):
    s,dim,c,j=q[4]; r=chunk_random(s,0,*c); v=[]; 
    g=chunk_random(s,0,*c); V=[g.next(31) for _ in range(400)]; n=j; i=4-1+0
    # V[0] is draw 1; v of k9 starts at draw 2
    v=V[1:]; i=4
    for _ in range(j): i=step(v,i)
    for _ in range(i+4): r.next(1)      # state after the flag draw
    return r.s
ST=[state(q) for q in O]
for j in range(11):
    for f in('long','i32','float'):
        S=[]
        for s in ST:
            r=Random(0); r.s=s
            for _ in range(j): r.next(1)
            x=r.long() if f=='long' else r.i32() if f=='i32' else r.next(24); S.append(scramble(x&F))
        V=table(S,200)
        for n in range(2,17):
            for v in range(n):
                e=((val(V,n)==v)!=em[:,None]).sum(0); k=np.argsort(e,kind='stable')[:2]; res+=[(int(e[i]),f'{f} at draw {j+1}',int(i)+1,f'nextInt({n})={v}') for i in k]
res.sort(key=lambda q:q[0]); print(len(O),'starts, missing',int(em.sum()),'best (wrong, generator, draw in it, test)'); [print('  ',q) for q in res[:10]]
# wide ones have two more draws: seed place may move with them
w=np.array([q[2] for q in O]); print('wide among them',int(w.sum()))
def last(q,s,extra=0):
    r=Random(0); r.s=s
    for _ in range((8 if q[2] else 6)+extra): r.next(1)
    return scramble(r.long()&F)
V=table([last(q,s) for q,s in zip(O,ST)],40); res=[]
for n in range(2,17):
    for v in range(n):
        e=((val(V,n)==v)!=em[:,None]).sum(0); res+=[(int(e[i]),int(i)+1,f'nextInt({n})={v}') for i in np.argsort(e,kind='stable')[:2]]
res.sort(key=lambda q:q[0]); print('seed in the last two draws of the part:',res[:4]); t=(val(V[:,8],4)==0)
for q,a,b in zip(O,em,t):
    if a!=b: print('   wrong:',q[4],'wide',q[2],'seen missing',a,'draw says missing',b,'blocks asked',q[3])
mix=[q for q in pickle.load(open('k13.pkl','rb')) if q[0] is None]; V2=table([last(q,state(q)) for q in mix],9); print('mixed ones: draw says missing',int((val(V2[:,8],4)==0).sum()),'of',len(mix))
