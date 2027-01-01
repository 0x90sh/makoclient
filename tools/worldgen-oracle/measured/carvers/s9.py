"""Turn 1: for each lone section 2 the range of turns that explains all its layers."""
import sys,pickle,math; from t13 import *; from s8 import line
from fast import *
def lone(seeds,dims,kk,p=.3,R_=24,iso=15):
    out=[]
    for s in seeds:
        st=paths(s,p,R_+2,1000,8); xy=np.array([(a[2],a[3]) for a in st]); D=np.abs(xy[:,None]-xy[None]).max(2); np.fill_diagonal(D,999); N=D.min(1)
        for dim,n in dims:
            w=World(f'sections-s{s}',s,dim)
            for i,(cx,cz,x,z,u,t,d) in enumerate(st):
                if max(abs(x),abs(z))>R_*16-16 or N[i]<iso or [j+1 for j in range(n) if int(d[j][7]*4)]!=[kk]: continue
                q=w.box(x,z,14)-np.array([x,100,z]); L=[]
                for y in sorted(set(q[:,1].tolist())):
                    a,o=layer(q,y); L.append((y,a+.5,o+.5))
                out.append((dim,(s,cx,cz),u,t,d,L))
        print('seed',s,len(out),flush=True)
    return out
def ok(a,o,c): return ((a-c)**2).sum(1).max()<((o-c)**2).sum(1).min()
if __name__=='__main__':
    seeds=[int(a) for a in sys.argv[1:]]
    W=lone(seeds,[(f'n{i}',i) for i in range(2,7)]+[('th2',2),('th3',3),('th4',4)],2); print(len(W),'lone second sections')
    G=np.arange(-.6,.6001,.002); U=[];lo=[];hi=[];bad=0;ids=[]
    for dim,i,u,t,d,L in W:
        a,b=DIR(u); th=2*np.pi*u; C=np.stack([a+np.cos(th+G),b+np.sin(th+G)]); g=np.ones(len(G),bool)
        for _,p,o in L: g&=((p**2).sum(1)[:,None]-2*p@C).max(0)<((o**2).sum(1)[:,None]-2*o@C).min(0)
        good=G[g]
        if not len(good) or not L: bad+=1; continue
        U.append(d[0]+d[1]); lo.append(min(good)-.001); hi.append(max(good)+.001); ids.append((dim,i))
    U=np.array(U);lo=np.array(lo);hi=np.array(hi); print('no turn explains',bad,'; turns from %.3f to %.3f, width of the ranges %.3f'%(lo.min(),hi.max(),np.median(hi-lo)))
    pickle.dump((U,lo,hi,ids),open('s9.pkl','wb'))
    with open(out+r'\c5-turn1.csv','w',newline='\n') as f:
        f.write('setting,seed,cx,cz,turn_above,turn_below\n'); [f.write(f'{a},{b[0]},{b[1]},{b[2]},{p:.4f},{q:.4f}\n') for (a,b),p,q in zip(ids,lo,hi)]
