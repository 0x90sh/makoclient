from turn import *; from s8 import line
import itertools
rows=[];bad=many=0;U=[];T1=[]
for s in(0,1):
    for dim,n in [('n4',4),('n5',5),('n6',6),('th4',4)]:
        for i,u,t,d,q in lone('sections',s,dim,n,4):
            a,b=DIR(u); t1=.2*(d[0][4]-d[0][5])*d[0][6]; th=2*np.pi*u; x=2*a+math.cos(th+t1); z=2*b+math.sin(th+t1)
            L=piece(q,20,x+math.cos(th+t1),z+math.sin(th+t1))
            if not L: many+=1; continue
            g=G[feasible(L,np.stack([x+np.cos(th+G),z+np.sin(th+G)]))]
            if len(g)==0: bad+=1; continue
            rows.append((dim,)+i+(g.min()-.001,g.max()+.001)); U.append(np.r_[d[0],d[1],d[2]]); T1.append(t1)
lo=np.array([r[4] for r in rows]);hi=np.array([r[5] for r in rows]); U=np.array(U);T1=np.array(T1)
with open(out+r'\c5-turn3.csv','w',newline='\n') as f: f.write('setting,seed,cx,cz,turn_above,turn_below\n'); f.writelines('%s,%d,%d,%d,%.4f,%.4f\n'%r for r in rows)
print('clean',len(rows),'touching',many,'not explained',bad); nm=[f'{k}.{i+1}' for k in(1,2,3) for i in range(8)]; res=[(line(T1[:,None],lo,hi),'T1 only')]
for i,j in itertools.combinations(range(24),2):
    for k in range(24):
        if k in(i,j): continue
        res.append((line(np.c_[T1,(U[:,i]-U[:,j])*U[:,k]],lo,hi),f'({nm[i]}-{nm[j]})*{nm[k]}')) if abs(np.corrcoef((U[:,i]-U[:,j])*U[:,k],(lo+hi)/2)[0,1])>.25 else None
res.sort(key=lambda q:q[0][0]); [print('  %.2f alpha, beta %s with %s'%(q[0][0],np.round(q[0][1],3),q[1])) for q in res[:8]]
