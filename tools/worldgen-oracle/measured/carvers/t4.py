from t2 import *
def table(s):
    L={n:[(b[:,0].mean()+.5,b[:,2].mean()+.5,b[:,1].min(),b[:,1].max(),len(b)) for b in blobs('heights',s,f'a{n}')] for n in ns}
    rows=[]
    for x,z,lo,hi,c in L[383]:
        r=[round(x,2),round(z,2)]; ok=True; near=[]
        for n in ns:
            m=[q for q in L[n] if abs(q[0]-x)<1.2 and abs(q[1]-z)<1.2]
            if len(m)!=1: ok=False;break
            r+= [int(m[0][2]),int(m[0][3]),m[0][4]]
        # single marks only, away from the floor and roof of the world
        if ok and all(4<=r[3+3*i]-r[2+3*i]+1<=5 and r[2+3*i]>-62 for i in range(6)): rows.append(r)
    return sorted(rows)
if __name__=='__main__':
  for s in(0,1):
    rows=table(s)
    with open(out+rf'\c3-heights-seed{s}.csv','w',newline='') as f:
        w=csv.writer(f); w.writerow(['mean_x','mean_z']+[f'{k}_{n}' for n in ns for k in('low','high','blocks')]); w.writerows(rows)
    print(s,len(rows)); 
    for r in rows[:10]: print(r[:2],[ (r[2+3*i]+r[3+3*i])/2+64 for i in range(6)])
