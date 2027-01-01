import sys; from t10 import *; from scipy.optimize import linprog
def circle(inside,outside):
    """largest margin t with |p-c|^2 <= w - t inside and >= w + t outside; unknown cx, cz, q = R^2 - |c|^2"""
    I=np.asarray(inside,float); O=np.asarray(outside,float)
    A=np.vstack([np.c_[-2*I,-np.ones(len(I)),np.ones(len(I))],np.c_[2*O,np.ones(len(O)),np.ones(len(O))]])
    b=np.r_[-(I**2).sum(1),(O**2).sum(1)]
    r=linprog([0,0,0,-1],A_ub=A,b_ub=b,bounds=[(None,None)]*3+[(None,10)]); 
    if r.status!=0: return None
    c=r.x[:2]; return c[0],c[1],r.x[2]+(c**2).sum(),r.x[3]
def layer(q,y):
    """cut blocks of a layer as an array and the ring of uncut ones around them"""
    a={(int(i),int(j)) for i,h,j in q if h==y}
    o={(i+u,j+v) for i,j in a for u in(-1,0,1) for v in(-1,0,1)}-a
    return np.array(sorted(a)),np.array(sorted(o))
if __name__=='__main__':
    rows=[]
    for s in(0,1):
        if not os.path.exists(R+rf'\discs-s{s}'): continue
        st=starts(s,.08,14); P={d:load(f'discs-s{s}',s,d)[0] for d in D}
        for i,(cx,cz,x,z,r) in enumerate(st):
            if max(abs(x),abs(z))>170 or near(st,i)<26: continue
            for d in D:
                if d=='df0': continue
                q=P[d]; q=q[(abs(q[:,0]-x)<13)&(abs(q[:,2]-z)<13)]-np.array([x,100,z])
                for y in sorted(set(q[:,1].tolist())):
                    a,o=layer(q,y); f=circle(a+.5,o+.5)
                    rows.append([s,cx,cz,x,z,d,y,len(a)]+(['']*4 if f is None else [round(v,4) for v in f]))
    with open(out+r'\c6-discs.csv','w',newline='\n') as f:
        w=csv.writer(f,lineterminator='\n'); w.writerow('seed,cx,cz,start_x,start_z,setting,dy,blocks,middle_dx,middle_dz,radius_sq,margin'.split(',')); w.writerows(rows)
    bad=[r for r in rows if r[11]=='' or r[11]<0]; print(len(rows),'layers, not a circle',len(bad)); print(bad[:3])
    for d in('base','hrf3','hrf2'):
        for r in [r for r in rows if r[5]==d and r[6]==0][:6]: print(r)
