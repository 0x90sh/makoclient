"""Search: which named generator, which position, which draws give the offsets of the centres."""
import csv,itertools,sys
from common import *
C=[tuple(int(v) for v in r[:3]) for r in list(csv.reader(open('centres_w1_y1290.csv')))[1:]]
keys='''barrier continents depth erosion final_density fluid_level_floodedness fluid_level_spread lava preliminary_surface_level ridges
temperature vegetation vein_gap vein_ridged vein_toggle aquifers_enabled default_block default_fluid disable_mob_generation legacy_random_source noise
noise_router ore_veins_enabled sea_level spawn_target surface_rule'''.split()
words=set()
for k in keys:
    t=k.split('_')
    for a in range(len(t)):
        for b in range(a+1,len(t)+1): w='_'.join(t[a:b]); words|={w,w[:-1]} if w.endswith('s') else {w}
names=[p+w for w in sorted(words) for p in('minecraft:','')]; print(len(names),'names',len(C),'centres')
def pos(x,y,z):
    i32=lambda v:(v+(1<<31))%(1<<32)-(1<<31)
    l=i32(3129871*x)^(116129781*z)^y; f=(l*l*42317861+l*11)&M64; f=f-(1<<64) if f>>63 else f; return (f>>16)&M64
box=[(x//16,y//12,z//16) for x,y,z in C]; off=[(x%16,y%12,z%16) for x,y,z in C]
places={}
for dx,dy,dz in itertools.product((-1,0,1),repeat=3):
    places['index',dx,dy,dz]=[pos(X+dx,Y+dy,Z+dz) for X,Y,Z in box]
    places['corner',dx,dy,dz]=[pos(16*(X+dx),12*(Y+dy),16*(Z+dz)) for X,Y,Z in box]
def outs(v): # value of draw v under every kind of use, as a fraction in 0..1 to multiply by n
    return {'int':(v&0xffffffff)/2**32,'float':(v>>40)/2**24,'double':(v>>11)/2**53}
hits=[]
for nm in names:
    for forks in range(3):
        g=named(SEED,nm)
        for _ in range(forks): g=Xo(g.long(),g.long())
        lo,hi=(g.lo,g.hi)
        for pl,H in places.items():
            alive={(ax,k,kind,n) for ax in range(3) for k in range(6) for kind in('int','float','double') for n in range(2,65)}
            for h,o in zip(H[:60],off):
                r=Xo(lo^h,hi); v=[outs(r.long()) for _ in range(6)]
                alive={(ax,k,kind,n) for ax,k,kind,n in alive if int(v[k][kind]*n)==o[ax]}
                if not alive: break
            if alive: hits.append((nm,forks,pl,sorted(alive))); print(hits[-1],flush=True)
print('fits:',len(hits))
# full check
for nm,forks,pl,al in hits:
    g=named(SEED,nm)
    for _ in range(forks): g=Xo(g.long(),g.long())
    lo,hi=g.lo,g.hi; bad=0
    for h,o in zip(places[pl],off):
        r=Xo(lo^h,hi); v=[outs(r.long()) for _ in range(6)]
        for ax,k,kind,n in al: bad+=int(v[k][kind]*n)!=o[ax]
    print('all centres: wrong',bad,'of',len(al)*len(off))
