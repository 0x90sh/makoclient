from geo import *; from jr import *
D=json.load(open('data/data.json'))
SET={n.split('/')[-1][:-5]:v['setups'] for n,v in D.items() if 'worldgen/structure/ruined' in n}
SIZE={'minecraft:'+n[len('data/minecraft/structure/'):-4]:v['size'] for n,v in D.items() if 'worldgen' not in n}
def draw(seed,name,cx,cz):
    r=large(seed,cx,cz); su=SET[name]
    i=0
    if len(su)>1:
        tot=sum(s['weight'] for s in su); f=r.float()
        for i,s in enumerate(su):
            f-=s['weight']/tot
            if f<0: break
    st=su[i]; p=st['air_pocket_probability']
    air=p>=1 if p in(0.0,1.0) else r.float()<p
    t='minecraft:ruined_portal/giant_portal_%d'%(1+r.int(3)) if r.float()<0.05 else 'minecraft:ruined_portal/portal_%d'%(1+r.int(10))
    rt=['NONE','CLOCKWISE_90','CLOCKWISE_180','COUNTERCLOCKWISE_90'][r.int(4)]
    m='NONE' if r.float()<0.5 else 'FRONT_BACK'
    return st,air,t,rt,m,r
def ps(x,y,z):
    x3=(x*3129871)&0xffffffff; x3-=(1<<32) if x3>>31 else 0
    h=s64(x3)^s64(z*116129781)^y
    return s64(s64(s64(h*h)*42317861)+s64(h*11))>>16
def cells(s,a):
    B=s['children'][0]['BB']
    for y in range(B[1],B[4]+1):
        for z in range(B[2],B[5]+1):
            for x in range(B[0],B[3]+1): yield x,y,z,a.at(x,y,z)
def unlocal(c,x,y,z):
    sz=SIZE[c['Template']]; px,pz=sz[0]//2,sz[2]//2
    dx,dz=x-c['TPX']-px,z-c['TPZ']-pz
    for _ in range((4-turn[c['Rotation']])%4): dx,dz=-dz,dx
    lx,lz=px+dx,pz+dz
    if c['Mirror']=='FRONT_BACK': lx=-lx
    return lx,y-c['TPY'],lz
def nm(t): return t.split('[')[0][10:]
def learned():
    L=collections.defaultdict(lambda:collections.defaultdict(list))
    for seed,s,b,a in samples('portal'):
        c=s['children'][0]
        for x,y,z,t in cells(s,a): L[c['Template']][unlocal(c,x,y,z)].append((t,b.at(x,y,z),JR(ps(x,y,z)),c,s['id'][10:],(x,y,z)))
    return L
