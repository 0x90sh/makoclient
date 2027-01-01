import sys,csv,collections; from k3 import *; from rule import chunk_random
def table(s,R_=28,p=.05,N=600):
    st={}
    for cx in range(-R_,R_):
        for cz in range(-R_,R_):
            r=chunk_random(s,0,cx,cz)
            if r.next(24)/2**24<p: st[(cx,cz)]=[r.next(31) for _ in range(N)]
    at=collections.defaultdict(list)
    for k,v in st.items():
        for i,a in enumerate(v): at[a].append((k,i+2))
    R=[r for r in csv.reader(open(T+rf'\k1-heights-seed{s}.csv'))][1:]; out=[];no=0;many=0
    for r in R:
        i=list(map(int,r[1:])); o=value(i[6:]); h=[(k,d,c) for v,c in o for k,d in at.get(v,()) if abs(k[0]*16+8-(i[1]+i[2])/2)<200 and abs(k[1]*16+8-(i[3]+i[4])/2)<200]
        if not o: no+=1
        out.append((r[0],i,o,h))
    return st,out,no
if __name__=='__main__':
    rows=[]
    for s in [int(a) for a in sys.argv[1:]]:
        st,out,no=table(s); print('seed',s,'pieces',len(out),'without a height',no,'found at a start chunk',sum(len(q[3])==1 for q in out),'at several',sum(len(q[3])>1 for q in out)); by=collections.defaultdict(set)
        for k,i,o,h in out:
            for c,d,cc in h: by[c].add(d); rows.append([s,c[0],c[1],d,k,i[0],cc])
        for c in sorted(by): print(c,sorted(by[c]),end=' ')
        print('\nfirst height at draw',collections.Counter(min(v) for v in by.values()),'| places modulo 12',collections.Counter(d%12 for v in by.values() for d in v))
    with open(T+r'\k2-draws.csv','w',newline='\n') as f: w=csv.writer(f,lineterminator='\n'); w.writerow('seed,cx,cz,draw_of_height,outline,blocks,start_above_lowest'.split(',')); w.writerows(rows)
