from readpos import *; from common import SEED
for nm,oc,fac in (('rs1',-5,1.5),('rs2',-6,4.0),('rs3',-8,1.0)):
    t=np.load(f'st/{nm}.npy'); x=(t[:,5]>0)&(t[:,7]>0)&(t[:,3]+1==t[:,4])&(t[:,1]>-40); t=t[x]; lv=t[:,4]
    r=np.mod(lv,40); print(nm,'centres with a level',len(t),'levels mod 40',dict(zip(*[a.tolist() for a in np.unique(r,return_counts=True)])))
    # two states: level in the lower or upper half of its period around 20 (a split by the value, whatever the exact rule)
    rel=(lv-20)-40*np.floor_divide(t[:,1],40); print('   level minus 20 minus 40 floor(cy/40):',dict(zip(*[a.tolist() for a in np.unique(rel,return_counts=True)])))
    res=search(one(SEED,f'{nm}_spread',oc),t[:,0],t[:,1],t[:,2],rel>0); print('   best',*res[:4],sep='\n      ')
