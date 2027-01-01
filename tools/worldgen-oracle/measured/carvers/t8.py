from t2 import *; from rule import *
rows=[]
for s in(0,1):
    st={}
    for cx in range(-9,9):
        for cz in range(-9,9):
            r=chunk_random(s,0,cx,cz); r.next(1); st[(cx,cz)]=(cx*16+r.int(16),cz*16+r.int(16))
    for (cx,cz),(x,z) in st.items():
        if not(-8<=cx<8 and -8<=cz<8) or min(x,z)<-122 or max(x,z)>121: continue
        if sum((x-a)**2+(z-b)**2<170 for a,b in st.values())>1: continue
        for d in('tiny10','tiny11','tiny12'):
            p=load('first-1',s,d)[0]; q=p[(abs(p[:,0]-x)<9)&(abs(p[:,2]-z)<9)]
            if len(q): rows.append([s,cx,cz,d,len(q),x,z,round(q[:,0].mean()+.5-x,3),round(q[:,2].mean()+.5-z,3)]+[int(v) for v in(q[:,0].min()-x,q[:,0].max()+1-x,q[:,2].min()-z,q[:,2].max()+1-z)])
            else: rows.append([s,cx,cz,d,0,x,z]+['']*6)
with open(out+r'\c5-first-marks.csv','w',newline='\n') as f:
    w=csv.writer(f,lineterminator='\n'); w.writerow('seed,cx,cz,setting,blocks,start_x,start_z,mean_dx,mean_dz,min_dx,max_dx,min_dz,max_dz'.split(',')); w.writerows(rows)
a=np.array([[r[7],r[8]] for r in rows if r[3]=='tiny11' and r[4]]); print(len(a),a.mean(0),np.hypot(*a.T).min(),np.hypot(*a.T).max(),np.hypot(a[:,0]-.5,a[:,1]-.5).max()); print(rows[:4])
