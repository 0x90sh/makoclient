import sys,csv; from k1 import *
NS=(512,1000,997,991,983,977); T=r'E:\mako\notes\wave1\sources-carvers\tables'
def table(s):
    A={n:{} for n in NS}
    for n in NS:
        for q in pieces(f'cave_states-s{s}',s,f'm{n}'): A[n].setdefault(q['key'],[]).append(q)
    rows=[]
    for k,v in A[1000].items():
        if all(len(A[n].get(k,()))==1 for n in NS):
            q=v[0]; rows.append([k,q['n'],int(q['lo'][0]),int(q['hi'][0]),int(q['lo'][2]),int(q['hi'][2]),int(q['hi'][1]-q['lo'][1])+1]+[int(A[n][k][0]['lo'][1]) for n in NS])
    return rows,{n:sum(map(len,A[n].values())) for n in NS}
for s in [int(a) for a in sys.argv[1:]]:
    rows,c=table(s); rows.sort(key=lambda r:(r[2],r[4]))
    with open(T+rf'\k1-heights-seed{s}.csv','w',newline='\n') as f:
        w=csv.writer(f,lineterminator='\n'); w.writerow('outline,blocks,min_x,max_x,min_z,max_z,tall'.split(',')+[f'low_{n}' for n in NS]); w.writerows(rows)
    print('seed',s,'pieces',c,'found in all six',len(rows)); [print(r) for r in rows[:6]]
