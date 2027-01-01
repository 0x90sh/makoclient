import sys; sys.argv=['x','none',"()"]
from low import *
D='../run7/aquifer-check2-53202541854'; rows=[]
for i,seed in enumerate((987654321987,-31337,20260606)):
    for nm,sea,k in(('ck_c',-20,C),('ck_d',-60,DD),('ck_a',63,A),('ck_b',150,B)):
        F,lev,P,fl,top,bot,a,l,wr,e=centres_of(D,i,seed,nm,sea,k); cy=F[:,1]; lo=min(-54,sea); fire=(P<cy+4)&(P+8<sea); kind=P+8<lo; any_=fire.any(0)
        # what the blocks say: 1 = sea level with the marker, 2 = lava up to -54 (air from -54 up, or lava under -54), 0 = cannot tell
        say=np.where((a>0)&(l==0),1,np.where((l>0)&(a==0)&(top<-54),2,np.where((a+l==0)&(bot<sea),2,0)))
        q=any_&(say>0); L=(fire&kind).any(0)&q; S=(fire&~kind).any(0)&q; one=q&(L!=S); print(seed,nm,'centres with a firing column',int(any_.sum()),'can tell',int(q.sum()),'| one kind only: wrong',int(((say==2)!=L)[one].sum()),'of',int(one.sum()),'| both kinds',int((L&S).sum()))
        for c in np.nonzero(L&S)[0]: rows.append((fire[:,c],kind[:,c],say[c],P[:,c]))
print(len(rows),'centres with both kinds; lava wins',sum(r[2]==2 for r in rows))
for n,f in(('lowest',lambda r:np.argmin(np.where(r[0],r[3],1e9))),('highest',lambda r:np.argmax(np.where(r[0],r[3],-1e9)))): print(n,'wrong',sum(r[1][f(r)]!=(r[2]==2) for r in rows))
left=rows; order=[]; rest=set(range(13))
while rest:
    ok=[c for c in rest if all((not r[0][c]) or r[1][c]==(r[2]==2) for r in left)]
    und=[c for c in ok if not any(r[0][c] for r in left)]
    print('could be next:',[OFF[c] for c in ok],'(no centre left that says anything:',len(und),') centres left',len(left))
    if not ok: print('NO ORDER FITS'); break
    pick=[c for c in ok if c not in und] or ok; 
    for c in pick[:1]: order.append(OFF[c]); rest.discard(c); left=[r for r in left if not r[0][c]]
    if not left: print('rest undecided:',[OFF[c] for c in rest]); break
print(order)
import pickle; pickle.dump([(r[0],r[1],int(r[2])) for r in rows],open('order.pkl','wb'))
