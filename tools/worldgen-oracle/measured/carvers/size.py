from turn import *; from s8 import ab
def middles(x,z,u,d,n):
    a,b=DIR(u); th=2*np.pi*u; T=0.; px,pz=x+0.,z+0.; o=[]
    for i in range(n):
        px+=math.cos(th); pz+=math.sin(th); o.append((px,pz)); th+=T; T=.5*T+.2*(d[i][4]-d[i][5])*d[i][6]
    return o
if __name__=='__main__':
    rows=[]
    for dim,n,th,vcf in [(f'n{i}',i,1,0) for i in range(2,7)]+[(f'th{i}',i,4,2) for i in range(2,5)]:
        for k in range(1,n+1):
            I=[]
            for s in(0,1):
                for i,u,t,d,q in lone('sections',s,dim,n,k):
                    m=middles(0,0,u,d,n)[k-1]; L=piece(q,20,*m)
                    if not L: continue
                    c=np.array(m); pts=[]; good=True
                    for y,p,o in L:
                        lo=((p-c)**2).sum(1).max(); hi=((o-c)**2).sum(1).min(); w=t[100+y-1+64]; good&=lo<hi; pts.append((y-.5,lo*w*w/16,hi*w*w/16))
                    if not good: continue
                    r=ab(pts)
                    if r is None: continue
                    f=.75+.25*d[k-1][0]; I.append([r[0]**.5,r[1]**.5,(r[4]/6)**.5/f/2,(r[5]/6)**.5/f/2])   # half width and half height, per factor; yScale 2
            if not I: continue
            I=np.array(I); rows.append([dim,n,th,vcf,k,len(I)]+[round(float(v),4) for v in(I[:,0].max(),I[:,1].min(),I[:,2].max(),I[:,3].min())])
    with open(out+r'\c6-size-along.csv','w',newline='\n') as f:
        w=csv.writer(f,lineterminator='\n'); w.writerow('setting,sections,thickness,centre_factor,section,paths,half_width_above,half_width_below,half_height_above,half_height_below'.split(',')); w.writerows(rows)
    for r in rows: print(r)
