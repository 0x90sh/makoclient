from order import *; import itertools
def u_(g): return g.next(24)/2**24
def two(a,b):
    def f(g,lo,hi):
        p=2.; r=hi-lo; A,B=((r-p)/2,(r+p)/2) if (a,b)==(0,1) else ((r+p)/2,(r-p)/2); x=u_(g); return float(F(lo+x*A+u_(g)*B))
    return f
def halves(g,lo,hi): return float(F(lo+(u_(g)+u_(g))*(hi-lo)/2))
def one_(g,lo,hi):
    r=hi-lo; p=2.; e=(r-p)/2; h=1/(e+p); x=u_(g)
    if x<h*e/2: return lo+math.sqrt(2*x*e/h)
    if x<h*e/2+h*p: return lo+e+(x-h*e/2)/h
    return hi-math.sqrt(2*(1-x)*e/h)
T={'A then B (small, large)':two(0,1),'B then A (large, small)':two(1,0),'two halves':halves,'one draw, inverse of the area':one_}
if __name__=='__main__':
    B=real('order',0,'trapezoid',16); ok=[]
    for k,f in T.items():
        d=diff(worlds(0,16,.3,100,1000,dict(BASE,th=('t',0.,6.,f)),{'after direction':('th',)}),B); print('trapezoid',k,d,flush=True); ok.append((d[0]+d[1],k))
    k=min(ok)[1]; B=real('order',0,'all',16); r=[]
    fl=dict(df=('u',.01,.06),th=('t',0.,6.,T[k]),hrf=('u',1.,6.),ys=('u',1.,5.),rot=('u',-.5,.5))
    for o in itertools.permutations(('rot','df','th','ys')):
        d=diff(worlds(0,16,.3,100,1000,fl,{'after direction':o,0:('hrf',)}),B); r.append((d[0]+d[1],o))
    r.sort(); print('all, with',k,r[:4],'of',len(r),'orders, cut',int(B.sum()),flush=True)
    for dim,ff,w in (('none',{},()),('trapezoid',dict(th=fl['th']),('th',)),('all',fl,r[0][1]),('rot',dict(rot=fl['rot']),('rot',)),('df',dict(df=fl['df']),('df',)),('ys',dict(ys=fl['ys']),('ys',)),('hrf',dict(hrf=fl['hrf']),())):
        print('seed 1',dim,diff(worlds(1,16,.3,100,1000,dict(BASE,**ff),{'after direction':w,0:('hrf',)}),real('order',1,dim,16)),flush=True)
