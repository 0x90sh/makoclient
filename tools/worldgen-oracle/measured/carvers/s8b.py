from s7 import *
for s in(0,1):
    print('seed',s,'yScale = vertical factor, block for block:',[np.array_equal(load(f'discs-s{s}',s,f'ys{i}')[0],load(f'discs-s{s}',s,f'vdf{i}')[0]) for i in range(4)],'; thickness and centre factor change nothing:',[np.array_equal(load(f'discs-s{s}',s,'base')[0],load(f'discs-s{s}',s,d)[0]) for d in('th0','th4','vcf0','vcf2')])
YS={'ys0':.5,'base':1,'ys1':2,'ys2':4,'ys3':8}
rows=[]
for s,cx,cz,t,L,g in J:
    g=copy.copy(g); tw=g.next(24)/2**24*(g.next(24)/2**24)
    for h in range(1,384):
        if g.int(1000)==0: g.next(1);g.next(1)
    d1=g.next(24)/2**24
    for d,f in YS.items():
        ys=[y for e,y,a,o in L if e==d]
        if not ys: continue
        V=1.5*(.75+.25*d1)*f; rows.append((V,min(ys),max(ys)))
rows.sort()
print('V, lowest, highest cut layer, and where e = 0 ends (V sqrt 6):')
for V,a,b in rows: print('%.3f %d %d  %.2f'%(V,a,b,V*6**.5),end=' | ')
# which simple limits fit: lowest = floor/ceil(c - V) ..., offsets free
import math
for nm,fn in(('floor',math.floor),('ceil',math.ceil),('trunc',int)):
    for k in np.arange(.5,2.6,.05):
        lo=[a-fn(-k*V) for V,a,b in rows]; hi=[b-fn(k*V) for V,a,b in rows]
        if len(set(lo))==1: print('\nlowest =',nm,'(-%.2f V) + %d'%(k,lo[0]),end='')
        if len(set(hi))==1: print('\nhighest =',nm,'(%.2f V) + %d'%(k,hi[0]),end='')
