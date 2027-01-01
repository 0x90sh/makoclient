import sys; from k9 import *
for s in [int(a) for a in sys.argv[1:]]:
    S=pickle.load(open(f'k6-{s}.pkl','rb')); ok=miss=extra=0
    for c,(h,v) in S.items():
        p=set(chain(v,I(v[2],I(v[1],I(v[0],15)+1)+1))); ok+=len(p&set(h)); miss+=len(set(h)-p); extra+=len(p-set(h))
        if p-set(h) or set(h)-p: print('  ',s,c,'predicted only',sorted(p-set(h)),'seen only',sorted(set(h)-p))
    print('seed',s,'chunks',len(S),'starts as predicted',ok,'seen but not predicted',miss,'predicted but nothing near',extra)
