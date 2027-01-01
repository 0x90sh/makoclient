from core import *; import itertools
R_=24; J=[]
for s in(0,1):
    st=paths(s,.3,26,1000,8); B=real(f'sections-s{s}',s,'n3',24)
    print('seed',s,'limit for shown sections only / for all:',[diff(world(st,24,3,th=1.,hrf=4.,ys=2.,reach=3,mode=m),B)[:2] for m in(1,2)],[diff(world(st,24,2,th=1.,hrf=4.,ys=2.,reach=3,mode=m),real(f'sections-s{s}',s,'n2',24))[:2] for m in(1,2)],flush=True)
    xy=np.array([(a[2],a[3]) for a in st]); E=np.abs(xy[:,None]-xy[None]).max(2); np.fill_diagonal(E,999); M=np.zeros(B.shape[:2],bool); I=[]
    for i,a in enumerate(st):
        if max(abs(a[2]),abs(a[3]))>360 or E[i].min()<24 or a[6][2][7]<.25 : continue
        M[a[2]+371:a[2]+398,a[3]+371:a[3]+398]=True; I.append(a)
    J.append((I,[B[a[2]+371:a[2]+398,a[3]+371:a[3]+398].copy() for a in I]))
def score(pd,n=3,mode=1):
    w=0
    for I,Bs in J:
        for a,b in zip(I,Bs):
            G=np.zeros((27,27,384),bool); off=np.zeros((9,9),bool)
            path(G,a[2]-13,a[3]-13,-64,a[2],100,a[3],float(np.float32(np.float32(a[4])*np.float32(2*math.pi))),0.,np.asarray(a[5],np.float32),np.asarray(a[6]),n,1.,4.,2.,1.,0.,0,3,mode,off,pd,YD,SIN,LOG); w+=int((G!=b).sum())
    return w
LOG=np.zeros((100,3))
if __name__=='__main__':
    print('lone starts with section 3',sum(len(j[0]) for j in J),'wrong without a turn in height',score(PD)); r=[]
    for i,j,k in itertools.permutations(range(8),3):
        if i<j:
            for c in(-.4,-.2,-.1,-.05,.05,.1,.2,.4): r.append((score(np.array([i,j,k,1,1,1,c])),c,f'(d{i+1}-d{j+1})*d{k+1}'))
    r.sort(); print(r[:10])
