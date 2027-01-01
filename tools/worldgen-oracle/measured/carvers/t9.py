from t2 import *; from rule import *
def starts(s,p,R=9,c=(0,0)):
    o=[]
    for cx in range(c[0]-R,c[0]+R):
        for cz in range(c[1]-R,c[1]+R):
            r=chunk_random(s,0,cx,cz)
            if r.float()<p: o.append((cx,cz,cx*16+r.int(16),cz*16+r.int(16),r))
    return o
if __name__=='__main__':
    rows=[]
    for s in(0,1):
        if not os.path.exists(R+rf'\growth-s{s}'): continue
        st=starts(s,.1); L=[set(map(tuple,load(f'growth-s{s}',s,f'df{i:02}')[0])) for i in range(1,25)]
        for cx,cz,x,z,r in st:
            far=min([max(abs(x-a[2]),abs(z-a[3])) for a in st if (a[0],a[1])!=(cx,cz)]+[x+128,z+128,127-x,127-z]); top=min(24,int((far/2-4)/1.15)) # about 1.15 blocks for 0.01
            if top<4: continue
            box=lambda P:{q for q in P if max(abs(q[0]-x),abs(q[2]-z))<far/2}
            B=[box(P) for P in L[:top]]; lost=[len(a-b) for a,b in zip(B,B[1:])]
            for i,(a,b) in enumerate(zip([set()]+B,B)):
                n=np.array(sorted(b-a)) if b-a else None
                rows.append([s,cx,cz,x,z,i+1,len(b),0 if n is None else len(n),len(a-b)]+(['']*2 if n is None else [round(n[:,0].mean()+.5-x,2),round(n[:,2].mean()+.5-z,2)]))
    with open(out+r'\c5-growth.csv','w',newline='\n') as f:
        w=csv.writer(f,lineterminator='\n'); w.writerow('seed,cx,cz,start_x,start_z,factor_percent,blocks,new,gone,new_mean_dx,new_mean_dz'.split(',')); w.writerows(rows)
    ids=sorted({tuple(r[:5]) for r in rows}); print(len(ids),'paths')
    for i in ids:
        q=[r for r in rows if tuple(r[:5])==i]; print(i[:3],'new',[r[7] for r in q],'gone',sum(r[8] for r in q))
