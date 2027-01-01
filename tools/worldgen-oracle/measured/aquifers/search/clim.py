from readpos import *; from common import SEED
t=np.load('st/cl1.npy'); k=t[:,1]>-40; t=t[k]; S=(t[:,5]>0)&(t[:,7]==0); E=(t[:,5]==0); print('cl1 S',S.sum(),'E',E.sum(),'mixed',(~S&~E).sum())
er=1.3*many(*one(SEED,'cl1_erosion',-6),*t[:,:3].T.astype(float)); de=.5+1.5*many(*one(SEED,'cl1_depth',-5),*t[:,:3].T.astype(float))
print('at the centre: E has erosion',er[E].min(),er[E].max(),'depth',de[E].min(),de[E].max()); 
a=er[E].max(); b=de[E].min(); ins=(er<=a)&(de>=b); print('S inside that corner',int((S&ins).sum()),'nearest S over the erosion border',er[S&(de>=b)].min(),'nearest S under the depth border',de[S&(er<=a)].max())
t=np.load('st/cl2.npy'); t=t[t[:,1]>-40]; print('cl2 (continents, ridges, temperature, vegetation): S',((t[:,5]>0)&(t[:,7]==0)).sum(),'E',(t[:,5]==0).sum(),'mixed',((t[:,5]>0)&(t[:,7]>0)).sum())
t=np.load('st/cl1.npy'); x=(t[:,5]>0)&(t[:,7]>0); print('mixed rows',t[x][:5].tolist())
for nm,sea in (('se1',-10),('se2',-60)):
    t=np.load(f'st/{nm}.npy'); lv=np.where((t[:,5]+t[:,6]>0)&(t[:,7]>0),t[:,4],9999); print(nm,'levels',dict(zip(*[a.tolist() for a in np.unique(lv,return_counts=True)])))
