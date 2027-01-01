from s11 import *
print('without',score(PD)); print('size',[(round(float(c),3),score(np.array([1,2,3,1,1,1,c]))) for c in np.arange(.05,.151,.01)])
r=[]
for i,j,k in itertools.permutations(range(8),3):
    if i<j: r+= [(score(np.array([i,j,k,1,1,1,c])),c,f'(d{i+1}-d{j+1})*d{k+1}') for c in(-.1,-.05,.05,.1,.2)]
r.sort(); print(r[:5])
for s in(0,1):
    st=paths(s,.3,26,1000,8); B=real(f'sections-s{s}',s,'n3',24); print('whole world n3, seed',s,diff(world(st,24,3,th=1.,hrf=4.,ys=2.,reach=3,pd=np.array([1,2,3,1,1,1,.1])),B))
