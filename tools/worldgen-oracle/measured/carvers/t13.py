"""Sections that stand alone because all others of the path are left out."""
from t11 import *; from sim1 import table; from sim1c import table_dir
DIR=table_dir(65536,0.,0)
def sections(r,ws,n,H=384):
    """draws of a path: direction, table, eight draws of each section"""
    r=copy.copy(r); u=r.float(); g=Random(r.long()); t=table(g,ws,H); return u,t,[[g.next(24)/2**24 for _ in range(8)] for _ in range(n)]
import copy
def alone(job,s,dim,p,R_,n,ws,ys,iso,pick=None,rot=False):
    """rows: start, number k of the only section, circle middle and radius for each layer"""
    st=starts(s,p,R_+2); P=load(job,s,dim)[0]; out=[]
    for i,(cx,cz,x,z,r) in enumerate(st):
        if max(abs(x),abs(z))>R_*16-14 or near(st,i)<iso: continue
        u,t,d=sections(r,ws,n); k=[j+1 for j in range(n) if int(d[j][7]*4)]
        if len(k)!=1: continue
        q=P[(abs(P[:,0]-x)<iso-6)&(abs(P[:,2]-z)<iso-6)&(abs(P[:,1]-100)<25)]-np.array([x,100,z]); L=[]
        for y in sorted(set(q[:,1].tolist())):
            a,o=layer(q,y); f=circle(a+.5,o+.5); L.append((y,a+.5,o+.5,f))
        out.append(((s,cx,cz),k[0],u,t,d,L))
    return out
if __name__=='__main__':
    import io
    rows=[]
    for s in(0,1):
        for w in alone(f'discs-s{s}',s,'df0',.08,12,2,1000,1,16):
            if w[1]!=2 or not w[5]: print(w[0],'only section',w[1],'layers',len(w[5])) if not w[5] else None; 
            if w[1]!=2: continue
            a,b=DIR(w[2])
            for y,ca,o,f in w[5]:
                rows.append([*w[0],w[1],y,len(ca)]+([round(float(v),4) for v in f]+[round(float(f[0]-a),3),round(float(f[1]-b),3)] if f else ['']*6))
            f=max((l for l in w[5] if l[3]),key=lambda l:len(l[1]))[3]; v=np.array([f[0]-a,f[1]-b]); e=np.angle(complex(*v)*complex(a,-b))
            print(w[0],'second step %.3f long, turned %.3f rad, R^2 %.3f +- %.2f; draws of section 1'%(np.hypot(*v),e,f[2],f[3]),[round(q,3) for q in w[4][0]])
    with open(out+r'\c5-second-sections.csv','w',newline='\n') as f:
        w=csv.writer(f,lineterminator='\n'); w.writerow('seed,cx,cz,section,dy,blocks,middle_dx,middle_dz,radius_sq,margin,step_dx,step_dz'.split(',')); w.writerows(rows)
