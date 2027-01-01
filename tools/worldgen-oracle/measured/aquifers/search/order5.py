import sys; DIR=sys.argv[1]; sys.argv=['x','none',"()"]
import io,contextlib
with contextlib.redirect_stdout(io.StringIO()):
    from low import *
a_,b_=OFF.index((-16,0)),OFF.index((16,0)); rows=[]
for o in(4,3,2):
    k=dict(flood=('floodedness',-10.,0.,-5),spread=('spread',0,0.,-2),lava=('lava',0,0.,-2),surface=('preliminary',-25.,70.,-o)); nm=f'or{o}'
    e={a:(const(c) if f==0 else n(SEED,f'{nm}_{b}',c,f,q,b=='preliminary')) for a,(b,c,f,q) in k.items()}; e.update(erosion=const(0),depth=const(0))
    v,w,org,I,F,lev=world(f'{DIR}/{nm}.npz',SEED,-20,**e); print(nm,'wrong',int(((v!=3)&(v!=w)).sum()),'stone',int((v==3).sum()),'of',v.size)
    ny=v.shape[0]; y=np.broadcast_to((np.arange(ny)+org[1])[:,None,None],v.shape); N=len(F); q=y>=-54; i=I[q]; b=v[q]; yy=y[q]; bot=np.full(N,9999); np.minimum.at(bot,i[b==0],yy[b==0]); g=np.bincount(i[b==1],minlength=N)
    P=np.array([np.floor(e['surface']((F[:,0]+a)//4*4.,F[:,1]*0.,(F[:,2]+b2)//4*4.)) for a,b2 in OFF]); cy=F[:,1]; say=np.where(g>0,1,np.where(bot<-20,2,0)); f=(P<cy+4)&(P+8<-20); f[0]|=cy-P[0]>20; kk=np.where(P+8<-54,2,1)
    s=(say>0)&f[a_]&f[b_]&(kk[a_]!=kk[b_])&~f[:min(a_,b_)].any(0); print('   can tell',int(s.sum()),'(-16,0) right',int((say[s]==kk[a_][s]).sum()),'(16,0) right',int((say[s]==kk[b_][s]).sum()))
