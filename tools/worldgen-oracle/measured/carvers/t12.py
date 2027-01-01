from s7 import *
def iv(a,o,c): return float(((a-c)**2).sum(1).max()),float(((o-c)**2).sum(1).min())
rows=[]
for s,cx,cz,t,L,g in J:
    c=np.array([np.cos(t),np.sin(t)])
    for d,y,a,o in L:
        lo,hi=iv(a,o,c); rows.append([s,cx,cz,d,y,len(a),round(lo,4),round(hi,4)])
with open(out+r'\c6-radii.csv','w',newline='\n') as f:
    w=csv.writer(f,lineterminator='\n'); w.writerow('seed,cx,cz,setting,dy,blocks,radius_sq_above,radius_sq_below'.split(',')); w.writerows(rows)
H={'hrf0':1,'hrf1':2,'base':3,'hrf2':5,'hrf3':8}
for s,cx,cz,t,L,g in J:
    v=copy.copy(g); dr=[round(v.next(24)/(1<<24),3) for _ in range(2)]
    print((cx,cz),'first two draws',dr,{d:[(y,'%.2f-%.2f'%(lo**.5/H[d],hi**.5/H[d])) for a,b,e,q,y,n,lo,hi in rows if (a,b,e)==(s,cx,cz) and q==d] for d in H})
