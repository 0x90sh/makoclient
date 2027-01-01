import sys,itertools
from common import *
D=sys.argv[1] if len(sys.argv)>1 else ''
INST="harp basedrum snare hat bass flute bell guitar chime xylophone iron_xylophone cow_bell didgeridoo bit banjo pling".split()
def jof(s):
    p=dict(a.split('=') for a in s[s.index('[')+1:-1].split(',')); return INST.index(p['instrument'])*50+(25 if p['powered']=='true' else 0)+int(p['note'])
def table(name,full=True):
    z=load(f'{D}/{name}.npz'); pal=np.array([jof(s) if 'note_block' in s else -1 for s in z['palette']])
    j=pal[z['blocks']]; y=np.arange(j.shape[1])+int(z['min_y'])
    k=(j-y[None,:,None,None]-1)%512
    return z['chunks'],k
def at(ch,k,x,y,z):
    i=[n for n,c in enumerate(ch) if c[0]==x>>4 and c[1]==z>>4][0]; return int(k[i,y+64,z&15,x&15])
if __name__=='__main__':
    import os
    for kind in ('legacy','modern'):
        N=[i for i in range(12) if os.path.exists(f'{D}/r1_{kind}_{i}.npz')]
        if not N: continue
        obs=[]
        for i in N:
            ch,k=table(f'r1_{kind}_{i}'); obs.append(at(ch,k,0,0,0))
            if i<2: print(kind,i,'range',k.min(),k.max(),'mean',k.mean(),'chunks',len(ch))
        print(kind,'k at 0,0,0',obs)
        hits=[]
        if kind=='legacy':
            def nth(s,k,m):
                r=Java(s)
                for _ in range(k): r.__getattribute__(m)()
                return r.__getattribute__(m)()
            firsts={'seed':SEED}
            for k in range(4):
                for m in('long','int'): firsts[f'{m}{k}']=nth(SEED,k,m)
            for (fn,f),pre,op in itertools.product(firsts.items(),('mako:',''),('xor','plus','hash','none')):
                def g(i):
                    h=jhash(f'{pre}r{i}'); return {'xor':f^(h&M64),'plus':f+h,'hash':h,'none':f}[op]
                for lvl in range(3):
                    for ks in itertools.product([(m,k) for m in('long','int') for k in range(4)],repeat=lvl):
                        for fk in range(4):
                            ok=[True,True]
                            for i in N:
                                s=g(i)
                                for m,k in ks: s=nth(s,k,m)
                                r=Java(s)
                                for _ in range(fk+1): v=r.next(24)
                                v>>=16
                                ok[0]&=v==obs[N.index(i)]; ok[1]&=255-v==obs[N.index(i)]
                                if not any(ok): break
                            if any(ok): hits.append((fn,pre,op,ks,fk,ok))
        else:
            for pre,lvl in itertools.product(('mako:','','minecraft:'),range(4)):
                for ks in itertools.product(range(4),repeat=lvl):
                  for reseed in itertools.product((0,1),repeat=lvl):
                    for fk in range(4):
                        ok=[True,True]
                        for i in N:
                            r=named(SEED,f'{pre}r{i}')
                            for k,q in zip(ks,reseed):
                                for _ in range(k): r.long()
                                r=Xo.from_seed(r.long()) if q else Xo(r.long(),r.long())
                            for _ in range(fk+1): v=r.long()
                            v>>=56
                            ok[0]&=v==obs[N.index(i)]; ok[1]&=255-v==obs[N.index(i)]
                            if not any(ok): break
                        if any(ok): hits.append((pre,ks,reseed,fk,ok))
        print(kind,'chains that fit',hits)
