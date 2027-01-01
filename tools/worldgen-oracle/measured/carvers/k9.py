"""C8: number of shapes of a chunk against draws 2, 3, 4."""
import sys,itertools,pickle,collections; from k7 import I
def step(v,i):
    p,T=(i+5,1+I(v[i+4],4)) if I(v[i+2],4)==0 else (i+3,1)
    for _ in range(T): p+=10 if I(v[p+4],10)==0 else 8
    return p+1            # index of the next height
def chain(v,n,i=4):
    o=[]
    for _ in range(n): o.append(i+2); i=step(v,i)
    return o
def load(seeds):
    S=[]
    for s in seeds:
        for c,(h,v) in pickle.load(open(f'k6-{s}.pkl','rb')).items():
            n=0
            if h:
                i=4; n=1
                while i+2<h[-1]: i=step(v,i); n+=1
            S.append((n,v,c,s))
    return S
if __name__=='__main__':
    S=load([int(a) for a in sys.argv[1:]]); print('chunks',len(S),'seen',sorted(collections.Counter(s[0] for s in S).items())); res=[]
    def test(name,f):
        low=extra=0
        for n,v,_,_ in S:
            k=f(v[0],v[1],v[2]); low+=max(n-k,0)>0; extra+=max(k-n,0)
        res.append((low*50+extra,low,extra,name))
    for o in itertools.permutations(range(3)):
        for a in range(2,65):
            for b in(0,1,2):
                for c in(0,1,2):
                    def f(*d,o=o,a=a,b=b,c=c):
                        x=I(d[o[0]],a)+b
                        if x<1: return 0
                        y=I(d[o[1]],x)+c
                        return I(d[o[2]],y) if y>0 else 0
                    test(f'nextInt(nextInt(nextInt({a})+{b})+{c}) draws {[q+2 for q in o]}',f)
    for a in range(2,65):
        test(f'smallest of three nextInt({a})',lambda *d,a=a:min(I(q,a) for q in d)); test(f'int({a} u v w)',lambda *d,a=a:int(a*d[0]*d[1]*d[2]/2**93))
        for i,j in itertools.permutations(range(3),2):
            for b in(0,1,2): test(f'nextInt(nextInt({a})+{b}) draws {i+2},{j+2}',lambda *d,a=a,b=b,i=i,j=j:(lambda x:I(d[j],x) if x>0 else 0)(I(d[i],a)+b))
        for i in range(3): test(f'nextInt({a}) draw {i+2}',lambda *d,a=a,i=i:I(d[i],a))
    res.sort(); print(len(res),'readings; best (chunks with more than predicted, predicted but not seen)'); [print(' ',q[1:]) for q in res[:7]]
