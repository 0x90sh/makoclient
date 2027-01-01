import sys,csv,math,pickle; from k9 import *; from core import real; from scipy.ndimage import label
import numpy as np
T_=r'E:\mako\notes\wave1\sources-carvers\tables'
def starts(s,N=1):
    """all starts with one part: position, draws of the part, their number"""
    o=[]
    for c,(h,v) in pickle.load(open(f'k6-{s}.pkl','rb')).items():
        n=I(v[2],I(v[1],I(v[0],15)+1)+1); i=4
        for j in range(n):
            flag=I(v[i+2],4)==0; o.append((c,j,c[0]*16+I(v[i-1],16),-500+I(v[i],1000),c[1]*16+I(v[i+1],16),flag,v[i+3:i+13],I(v[i+7],10)==0)); i=step(v,i)
    return o
if __name__=='__main__':
    rows=[]
    for s in(0,1):
        W=real(f'cave_states-s{s}',s,'m1000',16,low=-512,H=1024); A=starts(s)
        for c,j,x,y,z,flag,d,wide in A:
            if flag or max(abs(x),abs(z))>240 or any((a[2],a[4])!=(x,z) and max(abs(a[2]-x),abs(a[4]-z))<40 and abs(a[3]-y)<40 for a in A): continue
            b=W[x+256-14:x+256+15,z+256-14:z+256+15,y+512-14:y+512+15]
            if b.shape!=(29,29,29): continue
            l,k=label(b,np.ones((3,3,3))); near=l[11:18,11:18,11:18]; ids=set(near[near>0].tolist())
            if not ids: rows.append([s,*c,j,x,y,z,int(wide),0,'','','']+d[:8]); continue
            q=np.argwhere(np.isin(l,list(ids)))-14; r=np.hypot(q[:,0]+.5,q[:,1]+.5); q=q[(r>3)&(r<12)]
            if len(q)<20: continue
            m=q.mean(0)+np.array([.5,.5,-.5]); rows.append([s,*c,j,x,y,z,int(wide),len(q)]+[round(float(a),3) for a in m]+d[:8])
    with open(T_+r'\k4-first-part.csv','w',newline='\n') as f: w=csv.writer(f,lineterminator='\n'); w.writerow('seed,cx,cz,shape,x,y,z,wide,blocks,middle_dx,middle_dz,middle_dy,d1,d2,d3,d4,d5,d6,d7,d8'.split(',')); w.writerows(rows)
    print('starts with one part, alone',len(rows),'with nothing near',sum(r[8]==0 for r in rows))
