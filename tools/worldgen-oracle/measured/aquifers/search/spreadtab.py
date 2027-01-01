from common import *
for i in range(26):
    t=np.load(f'st/spread_{i}.npy'); x=(t[:,5]>0)&(t[:,7]>0)&(t[:,1]>-50); ex=x&(t[:,3]+1==t[:,4]); bad=x&~ex
    lv,c=np.unique(t[ex,4],return_counts=True); print(round(-1.25+.1*i,2),'levels',lv.tolist(),'counts',c.tolist() if i%9==0 else '','not flat',int(bad.sum()),'lava',int((t[t[:,1]>-50,6]>0).sum()))
