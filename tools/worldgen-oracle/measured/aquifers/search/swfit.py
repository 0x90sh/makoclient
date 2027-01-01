from lnfit import *
SPEC.update(sw1=(-10.,0,0,100,60.,-6),sw2=(-10.,0,0,100,20.,-5),sw3=(.35,0,0,100,60.,-6),sw4=(.35,0,0,100,20.,-5),sw5=(0.,1.6,-5,100,20.,-5))
def get(nm,sea=100):
    t=T(nm); t=t[(t[:,1]>-50)]; c,f,o,b,fp,op=SPEC[nm]; v=flood(nm,t,c,f,o) if f else np.full(len(t),c); P=np.floor(surf(nm,t,b,fp,op)).astype(int)
    wet=(t[:,5]+t[:,6])>0; dry=t[:,7]>0; return t,v,P,wet,dry
if __name__=='__main__':
    for nm in('sw1','sw2'):
        t,v,P,wet,dry=get(nm); lev=np.where(wet&dry,t[:,4],-9999); print(nm,'levels',dict(zip(*[a.tolist() for a in np.unique(lev,return_counts=True)])))
        S=wet; E=~wet&(t[:,4]<100); print('  S',S.sum(),'E',E.sum()); cy=t[:,1]; res=[]
        near=P<cy+4
        for c in range(-40,41):
            low=P<100-c
            for k,f in (('any column: both',(near&low).any(0)),('any near, lowest under',near.any(0)&low.any(0)),('any near, own under',near.any(0)&low[OWN]),('any near, all under',near.any(0)&low.all(0)),('own near, own under',near[OWN]&low[OWN])): res.append((int((f&E).sum()+(~f&S).sum()),k,c))
        res.sort(); print('  ',*res[:6],sep='\n   ')
