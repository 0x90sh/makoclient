"""Turn 1 against the draws of the sections: every form of plan S9, constants free."""
import pickle,itertools,numpy as np
from s8 import line
U,lo,hi,ids=pickle.load(open('s9.pkl','rb')); K=8; nm=[f'd{i+1}' for i in range(8)]; o=np.ones(len(lo)); res=[]
def add(name,X): r=line(np.c_[o,X],lo,hi); res.append((r[0],name,[round(float(c),4) for c in r[1]] if r[1] is not None else None))
R=range(K); u=U[:,:8]
for i in R: add(nm[i],u[:,i])
for i,j in itertools.combinations(R,2): add(f'{nm[i]}-{nm[j]}',u[:,i]-u[:,j])
for i,j in itertools.combinations_with_replacement(R,2): add(f'{nm[i]}*{nm[j]}',u[:,i]*u[:,j])
for i,j,k in itertools.product(R,R,R):
    if i<j: add(f'({nm[i]}-{nm[j]})*{nm[k]}',(u[:,i]-u[:,j])*u[:,k])
    if i!=j and i<=j<=k: add(f'{nm[i]}*{nm[j]}*{nm[k]}',u[:,i]*u[:,j]*u[:,k])
    if j<=k: add(f'({nm[i]}-.5)*{nm[j]}*{nm[k]}',(u[:,i]-.5)*u[:,j]*u[:,k])
for i,j in itertools.product(R,R): add(f'({nm[i]}-.5)*{nm[j]}',(u[:,i]-.5)*u[:,j])
res.sort(key=lambda q:q[0]); print(len(res),'forms,',len(lo),'turns; miss in half ranges (up to 1 fits)'); [print('  %.2f %s %s'%q) for q in res[:8]]
