"""Are the points in boxes? For each axis and period: how many remainders never occur. And the whole-number positions."""
import pickle,sys
import numpy as np
from scipy.spatial import cKDTree
lab,P,c,(y0,z0,x0)=pickle.load(open(sys.argv[1],'rb'))
S=lab.shape; n=len(c); Q=P[:n]+[y0,z0,x0]; big=c>1500
ins=big.copy()
for a in range(3): ins&=(P[:n,a]>6)&(P[:n,a]<S[a]-7)
print('regions',n,'inside',ins.sum(),'distance to whole numbers',np.abs(Q[ins]-np.round(Q[ins])).mean(0))
R=np.round(Q).astype(int)
for a,nm in ((2,'x'),(0,'y'),(1,'z')):
    v=R[ins][:,a]; out=[]
    for p in range(4,65):
        h=np.bincount(v%p,minlength=p); out.append((int((h==0).sum())/p,p,int((h==0).sum())))
    print(nm,'periods with the most empty remainders',sorted(out,reverse=True)[:6]); p=sorted(out,key=lambda t:(-t[0],t[1]))[0][1]; print('   counts',np.bincount(v%p,minlength=p).tolist())
pickle.dump((R,ins,c),open(sys.argv[1]+'.R','wb'))
