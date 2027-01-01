"""Canyons whose fields draw numbers; where they draw is an argument."""
from core import *; from rule import chunk_random,Random; import sys
F=np.float32; TAU=F(2*math.pi)
MAIN=('before y','before z','before direction','after direction'); PATH=('before table','after table')
def val(spec,g):
    k=spec[0]
    if k=='u': return float(F(F(g.next(24)/2**24)*F(F(spec[2])-F(spec[1])))+F(spec[1]))
    return spec[3](g,*spec[1:3])
def one(s,place,cx,cz,p,y,ws,fields,where,low=-64,H=384,secs=None):
    """fields: name -> number or spec; where: place -> names in order; returns None or the arguments of a path"""
    r=chunk_random(s,place,cx,cz)
    if not r.next(24)/2**24<p: return None
    v={k:f for k,f in fields.items() if not isinstance(f,tuple)}
    def at(pl,g):
        for n in where.get(pl,()):
            if isinstance(fields[n],tuple): v[n]=val(fields[n],g)
    x=cx*16+r.int(16); at('before y',r); yy=y if isinstance(y,int) else y(r) if callable(y) else y[0]+r.int(y[1]-y[0]+1); at('before z',r); z=cz*16+r.int(16)
    at('before direction',r); u=r.next(24)/2**24; at('after direction',r); g=Random(r.long()); at('before table',g)
    w=np.empty(H,np.float32)
    for h in range(H):
        if h==0 or g.int(ws)==0: f=F(1)+F(g.next(24)/2**24)*F(g.next(24)/2**24)
        w[h]=f
    at('after table',g)
    if secs: n=secs
    else: n=int(F(112)*F(v['df'])) if 'df' in v else 0
    d=np.empty((n,8)); hr=np.full(n,float(v.get('hrf',1.)) if 'hrf' in v else 1.); inner={k:w_ for k,w_ in where.items() if isinstance(k,int)}
    for i in range(n):
        for j in range(8):
            for nm in inner.get(j,()):
                q=val(fields[nm],g) if isinstance(fields[nm],tuple) else fields[nm]
                if nm=='hrf': hr[i]=q
                elif i==0: v[nm]=q
            d[i,j]=g.next(24)/2**24
        for nm in inner.get(8,()):
            q=val(fields[nm],g) if isinstance(fields[nm],tuple) else fields[nm]
            if nm=='hrf': hr[i]=q
            elif i==0: v[nm]=q
    return x,yy,z,float(F(u)*TAU),v,w,d,n,hr
def worlds(s,R_,p,y,ws,fields,where,place=0,low=-64,H=384,extra=8,G=None,C=(0,0)):
    if G is None: G=np.zeros((R_*32,R_*32,H),bool)
    L=np.zeros((400,3)); off=np.zeros((41,41),bool)
    for cx in range(C[0]-R_-extra,C[0]+R_+extra):
        for cz in range(C[1]-R_-extra,C[1]+R_+extra):
            o=one(s,place,cx,cz,p,y,ws,fields,where,low,H)
            if o is None: continue
            x,yy,z,t,v,w,d,n,hr=o
            path(G,(C[0]-R_)*16,(C[1]-R_)*16,low,x,yy,z,t,float(F(v['rot'])),w,d,n,v['th'],hr,v['ys'],v.get('vdf',1.),v.get('vcf',0.),1,3,1,off,PD,YD,SIN,L,8)
    return G
BASE=dict(df=.03,th=1.,hrf=3.,ys=2.,rot=0.)
PLACES=list(MAIN)+list(PATH)+list(range(9))
if __name__=='__main__':
    for s in(0,):
        print('none',diff(worlds(s,16,.3,100,1000,BASE,{}),real('order',s,'none',16)),flush=True)
        for f,sp in (('rot',('u',-.5,.5)),('df',('u',.01,.06)),('th',('u',0.,6.)),('hrf',('u',1.,6.)),('ys',('u',1.,5.))):
            B=real('order',s,f,16); r=[]
            for pl in PLACES:
                if f=='df' and isinstance(pl,int): continue   # the number of sections is needed before the first
                d=diff(worlds(s,16,.3,100,1000,dict(BASE,**{f:sp}),{pl:(f,)}),B); r.append((d[0]+d[1],pl))
            r.sort(key=lambda q:q[0]); print(f,r[:4],flush=True)
