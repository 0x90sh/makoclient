from t9 import *
D=['base']+[a+str(i) for a,n in(('df',1),('th',5),('hrf',4),('ys',4),('vdf',4),('vcf',3),('ws',4),('rot',4)) for i in range(n)]
def near(st,i): return min(max(abs(st[i][2]-a[2]),abs(st[i][3]-a[3])) for j,a in enumerate(st) if j!=i)
if __name__=='__main__':
    rows=[]
    for s in(0,1):
        if not os.path.exists(R+rf'\discs-s{s}'): continue
        st=starts(s,.08,14); P={d:load(f'discs-s{s}',s,d)[0] for d in D}
        for i,(cx,cz,x,z,r) in enumerate(st):
            if max(abs(x),abs(z))>180 or near(st,i)<14: continue
            h=min(near(st,i)/2,30)
            row=[s,cx,cz,x,z]
            for d in D:
                q=P[d]; q=q[(abs(q[:,0]-x)<h)&(abs(q[:,2]-z)<h)]; row.append(len(q))
            rows.append(row)
    with open(out+r'\c6-discs-counts.csv','w',newline='\n') as f:
        w=csv.writer(f,lineterminator='\n'); w.writerow(['seed','cx','cz','start_x','start_z']+D); w.writerows(rows)
    print(len(rows)); print(D)
    for r in rows: print(r)
