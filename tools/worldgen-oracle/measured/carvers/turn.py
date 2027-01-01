"""Lone section k of a path: the range of directions of its last step that explains all its layers, given the steps before."""
from t2 import out
import sys,csv,pickle,math,numpy as np
from scipy.ndimage import label
from fast import *; from t13 import DIR
G=np.arange(-.7,.7001,.002)
def piece(q,h,mx,mz):
    """blocks of each layer that hang together with the block under the expected middle, and the ring around them"""
    L=[]
    for y in np.unique(q[:,1]):
        g=np.zeros((2*h+3,2*h+3),bool); p=q[q[:,1]==y]; g[p[:,0]+h+1,p[:,2]+h+1]=True
        l,_=label(g); i=l[int(math.floor(mx))+h+1,int(math.floor(mz))+h+1]
        if i==0: continue
        m=l==i; r=np.zeros_like(m); r[1:]|=m[:-1]; r[:-1]|=m[1:]; r[:,1:]|=m[:,:-1]; r[:,:-1]|=m[:,1:]; r&=~m
        if m[0].any() or m[-1].any() or m[:,0].any() or m[:,-1].any() or m[1].any() or m[-2].any() or m[:,1].any() or m[:,-2].any(): return None
        L.append((int(y),np.argwhere(m)-h-.5,np.argwhere(r)-h-.5))
    return L
def feasible(L,C):
    """for middles C (2, n): which explain all layers"""
    g=np.ones(C.shape[1],bool)
    for _,p,o in L: g&=((p**2).sum(1)[:,None]-2*p@C).max(0)<((o**2).sum(1)[:,None]-2*o@C).min(0)
    return g
def lone(job,s,dim,n,k,p=.3,R_=24,y=100,h=20):
    """(chunk, direction, table, draws, layers) of starts whose only visible section is k"""
    w=World(f'{job}-s{s}',s,dim)
    for (cx,cz,x,z,u,t,d) in paths(s,p,R_+2,1000,8):
        if max(abs(x),abs(z))>R_*16-h-2 or [j+1 for j in range(n) if int(d[j][7]*4)]!=[k]: continue
        a,b=DIR(u); yield (s,cx,cz),u,t,np.array(d),w.box(x,z,h)-np.array([x,y,z])
if __name__=='__main__':
    rows=[];bad=0;many=0
    for s in(0,1):
        for dim,n in [('n2',2),('n3',3),('n4',4),('th2',2),('th3',3)]:
            for i,u,t,d,q in lone('sections',s,dim,n,2):
                a,b=DIR(u); L=piece(q,20,2*a,2*b)
                if not L: many+=1; continue
                th=2*np.pi*u; g=G[feasible(L,np.stack([a+np.cos(th+G),b+np.sin(th+G)]))]
                if len(g)==0: bad+=1; continue
                rows.append((dim,)+i+(g.min()-.001,g.max()+.001))
    lo=np.array([r[4] for r in rows]);hi=np.array([r[5] for r in rows]); print('clean',len(rows),'touching others or not seen',many,'not explained',bad,'| ranges hold 0:',int(((lo<=0)&(hi>=0)).sum()),'| half of the ranges are narrower than %.3f'%np.median(hi-lo),'| all hold',lo.max(),hi.min())
    with open(out+r'\c5-turn1.csv','w',newline='\n') as f: f.write('setting,seed,cx,cz,turn_above,turn_below\n'); f.writelines('%s,%d,%d,%d,%.4f,%.4f\n'%r for r in rows)
