import sys,csv,pickle,numpy as np,numba as nb; from lcg import jump; from k2 import NS,T
LOW=-500
def crt(res,mods):
    x,m=0,1
    for r,n in zip(res,mods): x+=m*(((r-x)*pow(m,-1,n))%n); m*=n
    return x%m
def value(l):
    o=[]
    for c in range(-300,301):
        y=[l[i]+c-LOW for i in range(6)]
        if any(not 0<=a<n for a,n in zip(y,NS)): continue
        v=crt(y[2:],NS[2:])
        if v<1<<31 and v%1000==y[1] and v>>22==y[0]: o.append((v,c))
    return o
@nb.njit(cache=True)
def follow(v1,v2,a,c):
    n=0;last=0
    for low in range(1<<17):
        s=(v1<<17)|low
        if ((s*a+c)&((1<<48)-1))>>17==v2: n+=1;last=s
    return n,last
if __name__=='__main__':
    for s in sys.argv[1:]:
        R=[r for r in csv.reader(open(T+rf'\k1-heights-seed{s}.csv'))][1:]; P=[]
        t={0:0,1:0,2:0}
        for r in R:
            i=list(map(int,r[1:])); o=value(i[6:]); t[min(len(o),2)]+=1
            if len(o)==1: P.append(dict(key=r[0],n=i[0],box=i[1:5],tall=i[5],v=o[0][0],c=o[0][1]))
        print('seed',s,'K1: pieces with no, one, more solutions',t); pairs=[]
        for a in range(len(P)):
            for b in range(len(P)):
                if a==b: continue
                A,B=P[a]['box'],P[b]['box']
                if A[0]-16<=B[1] and B[0]-16<=A[1] and A[2]-16<=B[3] and B[2]-16<=A[3]:
                    for k in range(1,401):
                        n,st=follow(P[a]['v'],P[b]['v'],*jump(k))
                        if n: pairs.append((a,b,k,st))
        import collections; print('K2: pairs found',len(pairs),'distances',sorted(collections.Counter(p[2] for p in pairs).items())[:60]); pickle.dump((P,pairs),open(f'k3-{s}.pkl','wb'))
