"""Own column first: when it lies more than D under the centre the answer is the world at the centre's height, else like the others. Then the order."""
import numpy as np, itertools
R=np.load('ckc_rows.npy'); O=[(0,0),(-16,0),(-32,0),(-48,0),(16,0)]+[(a,b) for a in(-32,-16,0,16) for b in(-16,16)]
P,cy,say=R[:,:13],R[:,13],R[:,14]; fire=(P<cy[:,None]+4)&(P+8<-20); lava=P+8<-54
def greedy(F,K,S,cols,log=False):
    left=np.ones(len(S),bool); rest=list(cols); order=[]; steps=[]
    while rest:
        ok=[c for c in rest if ((K[:,c]==(S==2))|~F[:,c])[left].all()]; inf=[c for c in ok if (F[:,c]&left).any()]
        steps.append([O[c] for c in inf]); 
        if not ok: return order,int(left.sum()),steps
        c=(inf or ok)[0]; order.append(O[c]); rest.remove(c); left&=~F[:,c]
    return order,0,steps
for D in list(range(4,40))+[999]:
    far=cy-P[:,0]>D; F,K=fire.copy(),lava.copy(); F[far,0]=True; K[far,0]=cy[far]<-54
    o,l,st=greedy(F,K,say,range(13)); 
    if l==0 or D in(999,19,20,21,12): print('D',D,'left without an order',l,o if l==0 else '')
    if l==0: [print('    step',i,'could be',s) for i,s in enumerate(st)]
