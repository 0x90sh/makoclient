from swfit import *
def borders(d): u=np.clip((d+8)/64,0,1); return -.8+1.2*u,-.3+1.1*u
def conds(P,cy,c,sea):
    low=P<sea-c; near=P<cy+4
    return {'any column under':low.any(0),'own under':low[OWN],'all under':low.all(0),'lowest and own':low.all(0)&low[OWN]}
if __name__=='__main__':
    for nm in('sw1','sw2'):
        t,v,P,wet,dry=get(nm); wet=t[:,5]>0; k=(t[:,1]>-42); cy=t[:,1]; E=k&~wet&(t[:,4]<100); S=k&wet; res=[]
        for c in range(-20,31):
            f=((P<cy+4)&(P<100-c)).any(0); g=((P<cy+4).any(0)&(P.min(0)<100-c)); h=((P<cy+4).any(0)&(P<100-c)[OWN]); res+=[(int((q&E).sum()+(~q&S).sum()),n,c) for q,n in((f,'one column both'),(g,'some near, lowest under'),(h,'some near, own under'))]
        res.sort(); print(nm,'S',S.sum(),'E',E.sum(),*res[:4])
    sea=100
    for nm in ('sw3','sw4','sw5'):
        t,v,P,wet,dry=get(nm); wet=t[:,5]>0; cy=t[:,1]; k=cy>-42; t,v,P,wet,dry,cy=t[k],v[k],P[:,k],wet[k],dry[k],cy[k]
        S0=((P<cy+4)&(P<sea-8)).any(0); m=P.min(0); L=np.minimum(40*np.floor_divide(cy,40)+20,m); res=[]
        for c in range(-20,31):
            for name,on in conds(P,cy,c,sea).items():
                for dn,dd in (('lowest',m-cy),('own',P[OWN]-cy)):
                    a,b=borders(dd); a=np.where(on,a,.4); b=np.where(on,b,.8); st=np.where(S0|(v>b),2,np.where(v>a,1,0)); lev=np.where(st==2,sea,np.where(st==1,L,-9999))
                    # every block of the centre seen must agree: highest fluid < level, lowest air >= level
                    bad=(t[:,3]>=lev)&wet | (t[:,4]<lev)&dry; res.append((int(bad.sum()),name,c,dn))
        res.sort(); print(nm,len(t),*res[:7],sep='\n   ')
