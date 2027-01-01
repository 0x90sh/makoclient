import csv,itertools,numpy as np; from k11 import T_
R=list(csv.DictReader(open(T_+r'\k4-first-part.csv'))); R=[r for r in R if int(r['blocks'])]
X=np.array([[float(r[k]) for k in('middle_dx','middle_dz','middle_dy')] for r in R]); D=np.array([[int(r[f'd{i}']) for i in range(1,9)] for r in R])
U=D/2**31; th=np.arctan2(X[:,1],X[:,0]); sl=np.arctan2(X[:,2],np.hypot(X[:,0],X[:,1])); res=[]
for k in range(8):
    for f in('float',8,16,360):
        u=U[:,k] if f=='float' else ((D[:,k]*f)>>31 if f&-f==f else D[:,k]%f)/f
        for m in np.arange(-4,4.5,.5):
            if m: e=np.exp(1j*(th-2*np.pi*m*u)); res.append((round(float(abs(e.mean())),3),f'draw {k+1}',f,float(m),round(float(np.angle(e.mean())/2/np.pi),3)))
res.sort(key=lambda q:-q[0]); print(len(R),'starts; direction (mean length, draw, as, turns, constant)',res[:4])
out=[]
for t,y in(('angle',sl),('tangent',np.tan(sl))):
    C=[(f'd{i+1}',U[:,i]) for i in range(8)]+[(f'd{i+1}-d{j+1}',U[:,i]-U[:,j]) for i in range(8) for j in range(i+1,8)]+[(f'd{i+1}*d{j+1}',U[:,i]*U[:,j]) for i in range(8) for j in range(i,8)]+[(f'(d{i+1}-.5)*d{j+1}',(U[:,i]-.5)*U[:,j]) for i in range(8) for j in range(8) if i!=j]
    for n,x in C:
        A=np.c_[np.ones(len(x)),x]; c,*_=np.linalg.lstsq(A,y,rcond=None); r=y-A@c; out.append((round(float(r.std()/y.std()),3),t,n,np.round(c,3).tolist()))
out.sort(key=lambda q:q[0]); print('slope (share of the spread that is left, as, form, constants)'); [print('  ',q) for q in out[:5]]
