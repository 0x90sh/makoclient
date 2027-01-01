"""The draws of one shape: flag at draw 2; then a number of parts of 8 draws, each with a test for 2 more. Every place and every test is tried."""
import sys,itertools; from k7 import *
def run(seeds):
    S=[(h,v) for s in seeds for h,v in pickle.load(open(f'k6-{s}.pkl','rb')).values() if h]
    def length(v,i,ck,cn,ca,R,tp,tn,tx):
        # v[i] is the height; returns draws to the next height
        if I(v[i+2],4)==0: p=i+3+R; T=ca+I(v[i+ck],cn)
        else: p=i+3; T=1
        for _ in range(T): p+=8+(2 if I(v[p+tp],tn)==tx else 0)
        return p+1-i+0
    res=[]
    for ck in(3,4,5):
        for cn in range(2,7):
            for ca in(0,1,2):
                for R in range(0,5):
                    for tp in range(8):
                        for tn in(8,9,10,11,12):
                            for tx in(0,tn-1):
                                bad=0;n=0
                                for h,v in S:
                                    i=h[0]-2; seen=set(h); L=h[-1]
                                    while i+2<=L: 
                                        seen.discard(i+2); n+=1
                                        try: i+=length(v,i,ck,cn,ca,R,tp,tn,tx)
                                        except IndexError: break
                                    bad+=len(seen)
                                    if bad>60: break
                                res.append((bad,(ck,cn,ca,R,tp,tn,tx),n))
    res.sort(key=lambda q:q[0]); print(len(res),'readings on',sum(len(h) for h,_ in S),'starts; starts that are not reached, (place of the count, n, plus, draws before the parts, place, n, value of the test for 2 more)'); [print(q) for q in res[:6]]
run([int(a) for a in sys.argv[1:]])
