from swfit2 import *
SPEC.update(lm1=(.6,0,0,200,60.,-5),lm2=(.6,0,0,200,60.,-5),cm1=(-10.,0,0,150,60.,-5))
for nm,sp in(('lm1',0.),('lm2',4.)):
    t,v,P,wet,dry=get(nm); cy=t[:,1]; raw=surf(nm,t,200,60.,-5); L=40*np.floor_divide(cy,40)+20+3*int(np.floor(sp/.3+1e-9)); res=[]
    wet=(t[:,5]+t[:,6])>0
    for n,m in {'lowest':P.min(0),'own':P[OWN],'highest':P.max(0),'none':np.full(len(t),9999),'lowest rounded to nearest':np.round(raw.min(0)),'lowest up':np.ceil(raw.min(0))}.items():
        for c in range(-12,13):
            lev=np.minimum(L,m+c); bad=(t[:,3]>=lev)&wet|(t[:,4]<lev)&dry; res.append((int(bad.sum()),n,c))
    res.sort(); lev=np.minimum(L,P.min(0)); print(nm,len(t),'limited and seen',int((wet&dry&(lev<L)).sum()),*res[:4])
t,v,P,wet,dry=get('cm1'); wet=t[:,5]>0; cy=t[:,1]; er=1.3*many(*one(SEED,'cm1_erosion',-6),*t[:,:3].T.astype(float)); de=.5+1.5*many(*one(SEED,'cm1_depth',-5),*t[:,:3].T.astype(float)); dark=(er<-.225)&(de>.9); S0=((P<cy+4)&(P<2031-8)).any(0); k=cy>-42
print('cm1: dark',int((dark&k).sum()),'sea level by the surface',int((S0&k).sum()),'both',int((dark&S0&k).sum()),'of these wet',int((dark&S0&k&wet).sum()),'rule surface first: wrong',int(((S0!=wet)&k).sum()))
t=T('cm2'); cy=t[:,1]; k=cy>-42; wet=t[:,5]>0; er=-.225+.02*many(*one(SEED,'cm2_erosion',-6),*t[:,:3].T.astype(float)); de=.9+.05*many(*one(SEED,'cm2_depth',-5),*t[:,:3].T.astype(float)); E=~wet&k
print('cm2 empty: erosion up to',er[E].max(),'depth from',de[E].min(),'| wet with depth over .9: erosion from',er[k&wet&(de>.9)].min(),'| wet with erosion under -.225: depth up to',de[k&wet&(er<-.225)].max(),'wrong',int((((er<-.225)&(de>.9))!=E)[k].sum()),'of',int(k.sum()))
for nm,c in(('fl1',.4),('fl2',.8)):
    t=T(nm); cy=t[:,1]; k=cy>-42; t=t[k]; v=c+.02*many(*one(SEED,f'{nm}_floodedness',-5),*t[:,:3].T.astype(float)); wet=t[:,5]>0; dry=t[:,7]>0; L=40*np.floor_divide(t[:,1],40)+20
    if nm=='fl1': a=v[~wet&(t[:,4]<L)].max(); b=v[wet].min()
    else: a=v[dry].max(); b=v[wet&~dry&(t[:,3]>=L)].min()
    print(nm,'border between',a,'and',b)
