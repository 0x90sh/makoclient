import sys; sys.argv=['x','none',"()"]
import io,contextlib
with contextlib.redirect_stdout(io.StringIO()):
    from low import *
D='../run7/aquifer-check2-53202541854'; rows=[]
for i,seed in enumerate((987654321987,-31337,20260606)):
    F,lev,P,fl,top,bot,a,l,wr,e=centres_of(D,i,seed,'ck_c',-20,C); cy=F[:,1]
    say=np.where((a>0)&(l==0),1,np.where((l>0)&(a==0)&(top<-54),2,np.where((a+l==0)&(bot<-20),2,0))); fire=(P<cy+4)&(P+8<-20); q=fire.any(0)&(say>0)
    for c in np.nonzero(q)[0]: rows.append((P[:,c].astype(int),int(cy[c]),int(say[c])))
np.save('ckc_rows.npy',np.array([list(p)+[c,s] for p,c,s in rows])); R=np.array([list(p)+[c,s] for p,c,s in rows]); cy=R[:,13]; say=R[:,14]; print(len(R))
# one column at a time: where it fires with each kind, how often does the answer agree, by how far the column lies under the centre
for c in range(13):
    p=R[:,c]; f=(p<cy+4)&(p+8<-20); k=np.where(p+8<-54,2,1); d=cy-p; out=[]
    for lo in range(-4,60,8): q=f&(d>=lo)&(d<lo+8)&(k==2); r=f&(d>=lo)&(d<lo+8)&(k==1); out.append(f'{lo}: {int((say[q]==2).sum())}/{int(q.sum())} {int((say[r]==1).sum())}/{int(r.sum())}')
    print(OFF[c],' | '.join(out))
