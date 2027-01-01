from turn import *; from s8 import line
import itertools
rows=[];bad=many=0;U=[]
for s in(0,1):
    for dim,n in [('n3',3),('n4',4),('n5',5),('n6',6),('th3',3),('th4',4)]:
        for i,u,t,d,q in lone('sections',s,dim,n,3):
            a,b=DIR(u); L=piece(q,20,3*a,3*b)
            if not L: many+=1; continue
            th=2*np.pi*u; g=G[feasible(L,np.stack([2*a+np.cos(th+G),2*b+np.sin(th+G)]))]
            if len(g)==0: bad+=1; continue
            rows.append((dim,)+i+(g.min()-.001,g.max()+.001)); U.append(np.r_[d[0],d[1]])
lo=np.array([r[4] for r in rows]);hi=np.array([r[5] for r in rows]); U=np.array(U)
print('clean',len(rows),'touching others',many,'not explained',bad,'hold 0:',int(((lo<=0)&(hi>=0)).sum()),'turns %.3f to %.3f, median range %.3f'%(lo.min(),hi.max(),np.median(hi-lo)))
with open(out+r'\c5-turn2.csv','w',newline='\n') as f: f.write('setting,seed,cx,cz,turn_above,turn_below\n'); f.writelines('%s,%d,%d,%d,%.4f,%.4f\n'%r for r in rows)
np.savez('turn3.npz',U=U,lo=lo,hi=hi)
nm=[f'{k}.{i+1}' for k in(1,2) for i in range(8)]; o=np.ones(len(lo)); res=[]; u=U
def add(name,X):
    # quick look by the middle first, the full test only for forms that could fit
    y=(lo+hi)/2; w=2/(hi-lo); A=np.c_[o,X]*w[:,None]; c,*_=np.linalg.lstsq(A,y*w,rcond=None); res.append((float(np.sqrt((((A@c)-y*w)**2).mean())),name,X))
R=range(16)
for i in R: add(nm[i],u[:,i])
for i,j in itertools.combinations(R,2): add(f'{nm[i]}-{nm[j]}',u[:,i]-u[:,j])
for i,j in itertools.combinations_with_replacement(R,2): add(f'{nm[i]}*{nm[j]}',u[:,i]*u[:,j])
for i,j in itertools.product(R,R): add(f'({nm[i]}-.5)*{nm[j]}',(u[:,i]-.5)*u[:,j])
for i,j,k in itertools.product(R,R,R):
    if i<j: add(f'({nm[i]}-{nm[j]})*{nm[k]}',(u[:,i]-u[:,j])*u[:,k])
    if i<=j<=k: add(f'{nm[i]}*{nm[j]}*{nm[k]}',u[:,i]*u[:,j]*u[:,k])
    if j<=k: add(f'({nm[i]}-.5)*{nm[j]}*{nm[k]}',(u[:,i]-.5)*u[:,j]*u[:,k])
res.sort(key=lambda q:q[0]); print(len(res),'forms; worst miss in half ranges of the best (up to 1 fits)')
fin=sorted(((lambda r:(r[0],q[1],r[1],q[0]))(line(np.c_[o,q[2]],lo,hi)) for q in res[:200]),key=lambda q:q[0])
for q in fin[:8]: print('  %.2f %s %s rms %.2f'%(q[0],q[1],np.round(q[2],4) if q[2] is not None else None,q[3]))
