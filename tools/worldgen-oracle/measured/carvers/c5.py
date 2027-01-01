from core import *; from size import middles
def where(s,job,dim,n,R_,st,A,B,num=14):
    D=np.argwhere(A!=B); D=D[:,[0,2,1]]+np.array([-R_*16,-64,-R_*16])
    M=[(i,k,m) for i,a in enumerate(st) for k,m in enumerate(middles(a[2],a[3],a[4],a[6],n)) if a[6][k][7]>=.25]
    P=np.array([m for _,_,m in M]); t={}
    for q in D:
        e=np.hypot(P[:,0]-q[0]-.5,P[:,1]-q[2]-.5); j=int(np.argmin(abs(e-6))) if False else int(np.argmin(e)); real_=B[q[0]+R_*16,q[2]+R_*16,q[1]+64]
        key=(M[j][0],); t.setdefault(key,[0,0]); t[key][0 if real_ else 1]+=1
    return sorted(((sum(v),v,k) for k,v in t.items()),reverse=True)[:num],len(t)
if __name__=='__main__':
    s=0; st=paths(s,.3,26,1000,8)
    for dim,n in(('n2',2),('n3',3)):
        A=world(st,24,n,th=1.,hrf=4.,ys=2.,reach=3); B=real(f'sections-s{s}',s,dim,24); t,l=where(s,'',dim,n,24,st,A,B); print(dim,'starts with wrong blocks',l,'of',len(st))
        for c,v,(i,) in t:
            a=st[i]; print('  missing, too many',v,'chunk',a[:2],'draws 5-8 of each section',[[round(x,3) for x in q[4:8]] for q in a[6][:n]])
