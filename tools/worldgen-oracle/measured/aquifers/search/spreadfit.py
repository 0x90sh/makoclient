from readpos import *; from common import SEED
data=[]
for nm,oc,fac in (('rs1',-5,1.5),('rs2',-6,4.0),('rs3',-8,1.0),('rl2',-5,1.5),('rl3',-5,1.5)):
    t=np.load(f'st/{nm}.npy'); x=((t[:,5]+t[:,6])>0)&(t[:,7]>0)&(t[:,3]+1==t[:,4])&(t[:,1]>-40)
    if nm=='rl3': x&=(t[:,4]!=63)
    data.append((one(SEED,f'{nm}_spread',oc),fac,t[x]))
def borders(xr,yr,per=40,mid=20):
    lo,hi={},{}; 
    for nz,fac,t in data:
        v=fac*many(*nz,apply(xr,t[:,0]),apply(yr,t[:,1]),apply(xr,t[:,2])); rel=t[:,4]-per*np.floor_divide(t[:,1],per)-mid
        for s in np.unique(rel): q=v[rel==s]; lo[int(s)]=min(lo.get(int(s),9e9),q.min()); hi[int(s)]=max(hi.get(int(s),-9e9),q.max())
    return lo,hi
best=[]
for yr in rules(128):
    for xr in (('index',16,0,1),('index',16,8,1),('index',15,0,1),('index',17,0,1),('corner',16,0,2),('centre',1,0,0)):
        lo,hi=borders(xr,yr); k=sorted(lo); over=sum(max(0,hi[a]-lo[b]) for a,b in zip(k,k[1:])); best.append((over,xr,yr))
best.sort(key=lambda t:t[0]); print(*best[:6],sep='\n')
lo,hi=borders(*best[0][1:]); k=sorted(lo)
for a,b in zip(k,k[1:]): print('from',a,'to',b,'between',hi[a],'and',lo[b])
xr,yr=best[0][1:]
for (nz,fac,t),nm in zip(data,('rs1','rs2','rs3','rl2','rl3')):
    v=fac*many(*nz,apply(xr,t[:,0]),apply(yr,t[:,1]),apply(xr,t[:,2])); rel=t[:,4]-40*np.floor_divide(t[:,1],40)-20
    m=np.floor(v/0.3)*3!=rel; print(nm,len(t),'wrong with 3 floor(v / 0.3)',int(m.sum())); 
    for a,b in list(zip(t[m],v[m]))[:5]: print('   ',a,b)
