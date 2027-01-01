from spread import *
from full import rnd
T=None
JIG=[]
def aged(t,x,y,z,p):
    n=t.split('[')[0][10:]; f=JR(ps(x,y,z)).float(); pr=p['Properties']
    if n=='obsidian': return 'crying_obsidian' if f<.15 else n
    if n=='gold_block': return 'air' if f<.3 else n
    if n=='netherrack': return 'magma_block' if f<.07 and not pr['cold'] else n
    if n=='lava':
        if pr['cold']: return 'netherrack'
        return 'magma_block' if p['VerticalPlacement']=='on_ocean_floor' or f<.2 else n
    if 'brick' in n: return 'brick'
    return n
class S:
    def __init__(s,q):
        s.q=q; seed,st,b,a=q; p=s.p=st['children'][0]; B=s.B=p['BB']; s.b=b; s.a=a; s.mid=mid(p); s.seed=seed; s.st=st
        fl=p['VerticalPlacement']=='on_ocean_floor'; s.surf=p['VerticalPlacement'] in('on_land_surface','on_ocean_floor')
        s.H={}; s.out={}
        for X in range(s.mid[0]-14,s.mid[0]+15):
            for Z in range(s.mid[1]-14,s.mid[1]+15):
                if b.at(X,b.b[1],Z) is None: continue
                s.H[X,Z]=top(b,X,Z,fl)-1
                if not(B[0]<=X<=B[3] and B[2]<=Z<=B[5]):
                    s.out[X,Z]={y:nm(a.at(X,y,Z)) for y in range(b.b[1],b.b[4]+1) if nm(a.at(X,y,Z)) in('netherrack','magma_block')}
        s.m=T[p['Template']]; s.c={}
    def cur(s,x,y,z):
        k=(x,y,z)
        if k in s.c: return s.c[k]
        p=s.p; B=s.B; r=None
        if B[0]<=x<=B[3] and B[1]<=y<=B[4] and B[2]<=z<=B[5]:
            t=s.m.get(unlocal(p,x,y,z))
            if t and t.split('[')[0]!='minecraft:air': r=aged(t,x,y,z,p)
            elif t and p['Properties']['air_pocket']: r='air'
        if r is None:
            o=s.b.at(x,y,z); r=nm(o) if o else 'stone'
        s.c[k]=r; return r
    def run(s,topskip,anyskip,colskip=frozenset(),one=frozenset(),loop='draw'):
        p=s.p; sz=SIZE[p['Template']]; r=rnd(s.seed,s.st); sh=r.int(max(1,8-(sz[0]+sz[2])//4)); cold=p['Properties']['cold']; over=p['Properties']['overgrown']
        ok=0; new={}; cells=[]
        for x in range(-14,15):
            for z in range(-14,15):
                d=abs(x)+abs(z)+sh
                if d>=14: continue
                X,Z=s.mid[0]+x,s.mid[1]+z; u=dbl((r.raw(),r.raw())); w={}
                if (X,Z) not in s.H: return ok,(x,z,'edge'),new,cells,r
                y=s.H[X,Z] if s.surf else min(s.H[X,Z],p['TPY'])
                if u<P[d] and abs(y-p['TPY'])<=3:
                    def g(yy): return new.get((X,yy,Z)) or s.cur(X,yy,Z)
                    def put(yy,sk):
                        cells.append((X,yy,Z))
                        if g(yy) in sk or (X,yy,Z) in one: return
                        w[yy]='netherrack' if cold or r.float()>=.07 else 'magma_block'
                    if g(y) not in colskip:
                        put(y,topskip)
                        if over: r.float()
                        k=1; put(y-1,anyskip)
                        while k<9 and r.float()<.5: k+=1; put(y-k,anyskip)
                for yy,t in w.items(): new[X,yy,Z]=t
                if (X,Z) in s.out:
                    if s.out[X,Z]!=w: return ok,(x,z,'want',w,'have',s.out[X,Z]),new,cells,r
                    ok+=1
        return ok,None,new,cells,r

def second2(s,new,r,limit=8):
    p=s.p; B=s.B; cold=p['Properties']['cold']; new=dict(new)
    def put(k): new[k]='netherrack' if cold or r.float()>=.07 else 'magma_block'
    for X in range(B[0]+1,B[3]):
        for Z in range(B[2]+1,B[5]):
            if (new.get((X,B[1],Z)) or s.cur(X,B[1],Z))!='netherrack': continue
            y=B[1]-1; put((X,y,Z)); k=0
            while k<limit and r.float()<.5: k+=1; y-=1; put((X,y,Z))
    return new
def main():
    Q=[S(q) for q in samples('portal')]
    def score(c,one=()):
        n=t=0
        for s in Q:
            ok,bad,*_=s.run(frozenset(),frozenset(),c); n+=bad is None; t+=ok
        return n,t
    names=collections.Counter()
    for s in Q:
        for c in set(s.run(frozenset(),frozenset())[3]): names[s.cur(*c)]+=1
    cols={'air','obsidian','lava','chest'}
    for t,pos,fs in JIG:
        print('JIG',t,pos,fs,[(s.a.at(*k)[10:40],nm(s.b.at(*k)),round(JR(ps(*k)).float(),3)) for s in Q if s.p['Template']==t for k in [next((X,y,Z) for X in range(s.B[0],s.B[3]+1) for y in [s.B[1]+pos[1]] for Z in range(s.B[2],s.B[5]+1) if unlocal(s.p,X,y,Z)==pos)]])
    best=score(frozenset(cols)); print('start',best,len(Q),flush=True)
    while True:
        res=sorted(((score(frozenset(cols|{n})),n) for n in names if n not in cols),reverse=True); print(res[:6],flush=True)
        if res[0][0]<=best: break
        best=res[0][0]; cols.add(res[0][1])
    print('RULE',cols,best)
    C=frozenset(cols)
    for s in Q:
        ok,bad,new,cells,r=s.run(frozenset(),frozenset(),C)
        if bad is None: continue
        mx,mz=s.mid; near=[(x,z) for x in range(-12,13) for z in range(-12,13) if (x,z)<(bad[0],bad[1])][-12:]
        print('BAD',s.p['Template'][24:],s.p['Rotation'],s.p['Mirror'],s.p['VerticalPlacement'],'TPY',s.p['TPY'],s.p['Properties'],'ok',ok,bad,[(x,z,s.H[mx+x,mz+z],[s.cur(mx+x,s.H[mx+x,mz+z]-d,mz+z) for d in range(3)]) for x,z in near if (mx+x,mz+z) in s.H])
    t=collections.Counter(); good=0; n=0
    for s in Q:
        ok,bad,new,cells,r=s.run(frozenset(),frozenset(),C)
        if bad is not None: continue
        new=second2(s,new,r); B=s.B; line=[]; n+=1; e=0
        for X in range(s.b.b[0],s.b.b[3]+1):
            for Z in range(s.b.b[2],s.b.b[5]+1):
                for y in range(s.b.b[1],s.b.b[4]+1):
                    w=new.get((X,y,Z)) or s.cur(X,y,Z); real=s.a.at(X,y,Z); rr='brick' if 'brick' in real else nm(real)
                    if w==rr or rr in('stone_slab','smooth_stone_slab') : continue
                    k=(w,rr,'below' if y<B[1] else 'box' if B[0]<=X<=B[3] and B[2]<=Z<=B[5] else 'side'); t[k]+=1
                    if y<B[1]: e+=1
                    line.append((X-B[0],y-B[1],Z-B[2],w,real[10:]))
        good+=e==0
        q=[r.raw() for _ in range(80)]
        print('REST',s.p['Template'][24:],s.p['VerticalPlacement'],s.p['Rotation'],s.p['Mirror'],'vines',s.p['Properties']['vines'],'over',s.p['Properties']['overgrown'],'below wrong',e,'left',len(line),line[:160 if s.p['Properties']['vines'] else 8],'next',[round(flt(v),2) for v in q] if s.p['Properties']['vines'] else '')
    print('BELOW exact',good,n); print(t.most_common(60))
    # every solid cell around a portal with vines, to find the order vines are tried in
    for s in Q[:]:
        if not s.p['Properties']['vines'] or s.run(frozenset(),frozenset(),C)[1] is not None: continue
        if s.p['Template'][24:] not in('portal_6','portal_1'): continue
        B=s.B; print('MAP',s.p['Template'],s.p['Rotation'],s.p['Mirror'])
        for y in range(B[1]-2,B[4]+2): print('y',y-B[1],[' '.join(nm(s.a.at(X,y,Z))[:4]+(''.join(k[0] for k in ('north','east','south','west') if k+'=true' in s.a.at(X,y,Z)) if 'vine' in s.a.at(X,y,Z) else '') for Z in range(B[2]-1,B[5]+2)) for X in range(B[0]-1,B[3]+2)])
