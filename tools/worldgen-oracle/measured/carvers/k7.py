import sys,pickle,collections,itertools
def I(v,n): return (v*n)>>31 if n&-n==n else v%n
def gaps(seeds):
    o=[]
    for s in seeds:
        for c,(h,v) in pickle.load(open(f'k6-{s}.pkl','rb')).items():
            for a,b in zip(h,h[1:]): o.append((b-a,v[a-2:a+60]))   # v[0] is the height itself
    return o
def tell(A,B,name,N=14):
    """a draw that is so for all of A and for none of B"""
    r=[]
    for k in range(1,N+1):
        for n in range(2,21):
            for x in range(n):
                e=sum(I(v[k],n)!=x for v in A)+sum(I(v[k],n)==x for v in B); r.append((e,k,f'nextInt({n}) = {x}'))
        for t in [i/40 for i in range(1,40)]:
            e=sum(v[k]/2**31>=t for v in A)+sum(v[k]/2**31<t for v in B); r.append((e,k,f'fraction < {t}')); r.append((len(A)+len(B)-e,k,f'fraction >= {t}'))
    r.sort(key=lambda q:q[0]); print(name,len(A),len(B),'best (wrong, draw after the height, test)',r[:5])
if __name__=='__main__':
    G=gaps([int(a) for a in sys.argv[1:]]); g=lambda *k:[v for a,v in G if a in k]
    tell(g(14),g(12),'(a) 14 against 12:'); tell([v for a,v in G if a>=22],g(12,14),'(b) 22 and more against 12 and 14:')
    print('long gaps: gap, and the draws 4 to 9 as fractions'); [print(a,[round(x/2**31,3) for x in v[1:10]]) for a,v in sorted(G,key=lambda q:q[0]) if a>=14]
