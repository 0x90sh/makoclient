from t2 import *
N=(256,211,223,227,229,233); P=('one','two','three','after','four','first')
for s in(0,1):
    with open(out+rf'\c2-places-seed{s}.csv','w',newline='\n') as f:
        w=csv.writer(f,lineterminator='\n'); w.writerow(['list','mean_x','mean_z']+[f'{k}_{n}' for n in N for k in('low','high')])
        for p in P:
            L=[[(b[:,0].mean()+.5,b[:,2].mean()+.5,int(b[:,1].min()),int(b[:,1].max())) for b in blobs('places',s,f'{p}{n}') if b[:,1].max()<290] for n in N]
            rows=[]
            for q in L[0]:
                r=[round(q[0],2),round(q[1],2)]
                for l in L:
                    m=[a for a in l if abs(a[0]-q[0])<1.2 and abs(a[1]-q[1])<1.2]
                    if len(m)!=1 or not 4<=m[0][3]-m[0][2]+1<=5 or m[0][2]<=-62: break
                    r+=m[0][2:]
                else: rows.append(r)
            rows.sort(); w.writerows([p]+r for r in rows); print(s,p,len(rows),[len(l) for l in L])
