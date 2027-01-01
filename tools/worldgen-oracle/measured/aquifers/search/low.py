"""Centres of ck_c / ck_d where server and rules differ: state seen against surface, sea level and height."""
import sys; sys.argv=['x','none',"()"]
from check import *
def centres_of(D,i,seed,nm,sea,k):
    v,w,o,I,F,lev=world(f'{D}/check{i}/{nm}.npz',seed,sea,**spec(nm,seed,**k)); e=spec(nm,seed,**k); ny=v.shape[0]; y=np.broadcast_to((np.arange(ny)+o[1])[:,None,None],v.shape); N=len(F); low=min(-54,sea); q=(y>=low)
    i=I[q]; b=v[q]; yy=y[q]; top=np.full(N,-9999); np.maximum.at(top,i[b>0],yy[b>0]); bot=np.full(N,9999); np.minimum.at(bot,i[b==0],yy[b==0]); nm_=np.bincount(i[b==1],minlength=N); nl=np.bincount(i[b==2],minlength=N); wrong=np.bincount(I[v!=w],minlength=N)
    P=np.array([np.floor(e['surface']((F[:,0]+a)//4*4.,F[:,1]*0.,(F[:,2]+b_)//4*4.)) for a,b_ in OFF]); fl=e['flood'](*F.T.astype(float))
    return F,lev,P,fl,top,bot,nm_,nl,wrong,e
if __name__=='__main__':
    D='../run7/aquifer-check2-53202541854'
    for nm,sea,k in(('ck_c',-20,C),('ck_d',-60,DD)):
        F,lev,P,fl,top,bot,a,l,wr,e=centres_of(D,0,987654321987,nm,sea,k); s=np.nonzero(wr>20)[0]; print(nm,'wrong centres',len(s),'of',int(((a+l)>0).sum()+((a+l==0)&(bot<9999)).sum()))
        rng=np.random.default_rng(0)
        for q in sorted(rng.permutation(s)[:22],key=lambda q:F[q,1]): print('  cy',F[q,1],'P own',int(P[0,q]),'lowest',int(P[:,q].min()),'v %.3f'%fl[q],'rules',int(lev[q]),'| server: fluid up to',int(top[q]),'air from',int(bot[q]),'marker',int(a[q]),'lava',int(l[q]),'wrong',int(wr[q]))
