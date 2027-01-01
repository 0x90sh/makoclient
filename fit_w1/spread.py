from portal import *
def mid(p): B=p['BB']; return B[0]+(B[3]-B[0]+1)//2,B[2]+(B[5]-B[2]+1)//2
def cols(s,b,a):
    """(dx,dz)->True/False/None(unknown) whether netherrack or magma was put there"""
    p=s['children'][0]; B=p['BB']; mx,mz=mid(p); out={}
    for dx in range(-22,23):
        for dz in range(-22,23):
            x,z=mx+dx,mz+dz
            if b.at(x,b.b[1],z) is None: continue
            out[dx,dz]=any(nm(a.at(x,y,z)) in('netherrack','magma_block') and nm(b.at(x,y,z))!='netherrack' for y in range(b.b[1],b.b[4]+1))
    return out
P=[1,1,1,1,1,1,1,.9,.9,.8,.7,.6,.4,.2]
IDX={'ruined_portal':10,'ruined_portal_desert':11,'ruined_portal_jungle':12,'ruined_portal_mountain':13,'ruined_portal_ocean':15,'ruined_portal_swamp':16}
def one(p): B=p['BB']; return B[0]>>4==B[3]>>4 and B[2]>>4==B[5]>>4
def stream(seed,s):
    B=s['children'][0]['BB']
    return XR(population(seedof(seed),(B[0]>>4)*16,(B[2]>>4)*16)+40000+IDX[s['id'][10:]])
def dbl(q): return ((q[0]>>38<<27)+(q[1]>>37))/(1<<53)
def flt(v): return (v>>40)/(1<<24)
def sim(seed,s,b,a,LIM=3,DEEP=8,log=None):
    """walk the columns before the box; compare all changed blocks in them; returns (columns right, columns)"""
    p=s['children'][0]; B=p['BB']; sz=SIZE[p['Template']]; r=stream(seed,s); r.raw();r.raw(); sh=r.int(max(1,8-(sz[0]+sz[2])//4))
    mx,mz=mid(p); v=p['VerticalPlacement']; fl=v=='on_ocean_floor'; surf=v in('on_land_surface','on_ocean_floor'); cold=p['Properties']['cold']; over=p['Properties']['overgrown']
    ok=n=0
    for x in range(-14,15):
        if mx+x>=B[0]: break
        for z in range(-14,15):
            d=abs(x)+abs(z)+sh
            if d>=14: continue
            u=dbl((r.raw(),r.raw())); X,Z=mx+x,mz+z
            want={}
            if u<P[d]:
                y=top(b,X,Z,fl)-1 if surf else p['TPY']
                if not surf or abs(y-p['TPY'])<=LIM:
                    def put(y): want[y]='netherrack' if cold or r.float()>=.07 else 'magma_block'
                    put(y)
                    if over and r.float()<.5: want[y+1]='leaves'
                    k=1; put(y-1)
                    while k<DEEP and r.float()<.5: k+=1; put(y-k)
            have={y:nm(a.at(X,y,Z)) for y in range(b.b[1],b.b[4]+1) if nm(a.at(X,y,Z)) in('netherrack','magma_block')}
            w={y:t for y,t in want.items() if t!='leaves'}
            n+=1
            if w==have: ok+=1
            else:
                if log is not None: log.append((v,p['Template'][24:],x,z,'want',w,'have',have,'TPY',p['TPY'],'was',[nm(b.at(X,y,Z)) for y in sorted(w)] if w else ''))
                return ok,n
    return ok,n
