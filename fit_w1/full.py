import spread
from spread import *
def rnd(seed,s):
    mx,mz=mid(s['children'][0]); r=XR(population(seedof(seed),(mx>>4)*16,(mz>>4)*16)+40000+IDX[s['id'][10:]]); r.raw(); r.raw(); return r
def walk(seed,s,b,a,groundmin=True):
    """all columns: yields (x,z,want dict, leaf y or None) with draws that do not depend on what is there"""
    p=s['children'][0]; sz=SIZE[p['Template']]; r=rnd(seed,s); sh=r.int(max(1,8-(sz[0]+sz[2])//4))
    mx,mz=mid(p); v=p['VerticalPlacement']; fl=v=='on_ocean_floor'; surf=v in('on_land_surface','on_ocean_floor'); cold=p['Properties']['cold']; over=p['Properties']['overgrown']
    out=[]
    for x in range(-14,15):
        for z in range(-14,15):
            d=abs(x)+abs(z)+sh
            if d>=14: continue
            u=dbl((r.raw(),r.raw())); X,Z=mx+x,mz+z; want={}; leaf=None
            if u<P[d]:
                g=top(b,X,Z,fl)-1; y=g if surf else min(g,p['TPY']) 
                if abs(y-p['TPY'])<=3:
                    def put(y): want[y]='netherrack' if cold or r.float()>=.07 else 'magma_block'
                    put(y)
                    if over and r.float()<.5: leaf=y+1
                    k=1; put(y-1)
                    while k<9 and r.float()<.5: k+=1; put(y-k)
            out.append((X,Z,want,leaf))
    return out,r
if __name__=='__main__':
    t=collections.Counter(); allok=0;n=0; where=collections.Counter()
    for q in samples('portal'):
        seed,s,b,a=q; p=s['children'][0]; B=p['BB']; n+=1; bad=0; first=None
        W,r=walk(*q)
        for X,Z,w,leaf in W:
            if b.at(X,b.b[1],Z) is None: continue
            inside=B[0]<=X<=B[3] and B[2]<=Z<=B[5]
            have={y:nm(a.at(X,y,Z)) for y in range(b.b[1],b.b[4]+1) if nm(a.at(X,y,Z)) in('netherrack','magma_block')}
            if inside:
                w={y:k for y,k in w.items() if y<B[1]}; have={y:k for y,k in have.items() if y<B[1]}
            else:
                pass
            for y in set(w)|set(have):
                if w.get(y)!=have.get(y):
                    bad+=1; where[p['VerticalPlacement'],'in' if inside else 'out',w.get(y),have.get(y),nm(b.at(X,y,Z)),nm(a.at(X,y,Z))]+=1
                    first=first or (X-mid(p)[0],Z-mid(p)[1])
        t[bad==0]+=1
        if bad>20: print(p['Template'][24:],p['VerticalPlacement'],p['TPY'],'bad',bad,'first',first)
    print(t); 
    for k,v in where.most_common(25): print(v,k)
