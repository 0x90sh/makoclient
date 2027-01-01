from readpos import *; from common import SEED
def states(nm,sea):
    """E no fluid though the region would show it, L own level, S sea level; -1 unclear."""
    t=np.load(f'st/{nm}.npy'); wet=(t[:,5]+t[:,6])>0; dry=t[:,7]>0; L=40*np.floor_divide(t[:,1],40)+20
    return t,wet,dry,L
def val(nm,c,f,o,t): return c+f*many(*one(SEED,f'{nm}_floodedness',o),*t[:,:3].T.astype(float))
print('deep (surface 2000), sea level 2031, spread 0')
for nm,c,f,o in (('rf1',.6,1.,-5),('rf2',.6,.6,-7)):
    t,wet,dry,L=states(nm,2031); v=val(nm,c,f,o,t); k=(t[:,1]>-40); S=wet&~dry&k; E=~wet&k; mix=wet&dry&k
    # a centre is surely S only when its region reaches over L, surely E only when its region reaches under L
    # top, low bounds of region: highest and lowest block seen
    hi=np.maximum(t[:,3],np.where(t[:,4]<9999,t[:,4],-9999)); 
    print(nm,'levels right',bool((t[mix,4]==L[mix]).all()),'E',v[E&(t[:,4]<L)].max(),'L',v[mix].min(),v[mix].max(),'S',v[S&(t[:,3]>=L)].min(), 'n',int((E&(t[:,4]<L)).sum()),int(mix.sum()),int((S&(t[:,3]>=L)).sum()))

print('near the surface: state by depth = surface - cy; for each depth the largest E, smallest and largest L, smallest S')
for nm,P,sea in (('cf1',300,2031),('cf2',100,63),('cf3',200,-20)):
    t,wet,dry,L=states(nm,sea); v=val(nm,0,1.6,-5,t); k=t[:,1]>-40; lev=np.where(dry,t[:,4],9999)
    S=wet&k&((~dry&(t[:,3]>=L))|(dry&(lev==sea)&(L!=sea))); E=~wet&k&(t[:,4]<np.minimum(L,sea if sea<9000 else L)); M=wet&dry&k&(lev==L)&(L!=sea)
    left=k&~S&~E&~M; other=wet&dry&k&(lev!=L)&(lev!=sea); print(nm,'S',S.sum(),'E',E.sum(),'L',M.sum(),'other levels',dict(zip(*[a.tolist() for a in np.unique(lev[other],return_counts=True)])))
    d=P-t[:,1]
    for lo in list(range(-60,100,4)):
        q=(d>=lo)&(d<lo+4); f=lambda m,g:('%7.3f'%g(v[q&m]) if (q&m).any() else '      -'); print('  depth %4d..%4d'%(lo,lo+3),'E max',f(E,np.max),'L',f(M,np.min),f(M,np.max),'S min',f(S,np.min),'n',int(q.sum()))
