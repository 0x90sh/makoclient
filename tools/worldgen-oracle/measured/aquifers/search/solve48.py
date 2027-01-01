"""h (48 bits) for each block from twelve draws of 8 bits: draw_i = top 8 bits of one Java Random step from (h xor T_i)."""
import numpy as np, numba as nb
nb.set_num_threads(4)
A=0x5DEECE66D
@nb.njit(cache=True)
def build(T):
    n=1<<24; key=np.empty(n,np.uint32); cnt=np.zeros(n+1,np.int64)
    for hh in range(n):
        k=0
        for i in range(3): k=(k<<8)|(((A*(hh^(int(T[i])>>24)))&0xffffff)>>16)
        key[hh]=k; cnt[k+1]+=1
    for i in range(n): cnt[i+1]+=cnt[i]
    pos=cnt.copy(); order=np.empty(n,np.uint32)
    for hh in range(n):
        order[pos[key[hh]]]=hh; pos[key[hh]]+=1
    return cnt,order
@nb.njit(parallel=True,cache=True)
def solve(T,cnt,order,u):
    m=len(T); parts=64; found=np.full((parts,8),-1,np.int64); num=np.zeros(parts,np.int64)
    for p in nb.prange(parts):
        size=(1<<24)//parts
        for hl in range(p*size,(p+1)*size):
            L=[0,0,0]
            for i in range(3):
                l=((A*(hl^(int(T[i])&0xffffff))+11)>>24)&0xffffff
                L[i]=((int(u[i])<<16)-l)&0xffffff
            for c in range(8):
                k=0
                for i in range(3): k=(k<<8)|(((L[i]>>16)+((c>>i)&1))&0xff)
                for q in range(cnt[k],cnt[k+1]):
                    h=(int(order[q])<<24)|hl; ok=True
                    for i in range(m):
                        if ((A*((h^int(T[i])))+11)&0xffffffffffff)>>40!=int(u[i]): ok=False; break
                    if ok and num[p]<8: found[p,num[p]]=h; num[p]+=1
    return found
if __name__=='__main__':
    import time
    rng=np.random.default_rng(1); T=rng.integers(0,1<<48,12); h=int(rng.integers(0,1<<48))
    u=np.array([((A*(h^int(t))+11)&((1<<48)-1))>>40 for t in T])
    t0=time.time(); cnt,order=build(T); print(time.time()-t0); 
    for _ in range(3):
        t0=time.time(); print(h,[int(v) for v in solve(T,cnt,order,u).ravel() if v>=0],time.time()-t0)
