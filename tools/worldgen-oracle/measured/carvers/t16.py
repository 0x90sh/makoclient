"""reach: which chunks are cut, and how far they are from the sections (only which, no rule)."""
import csv,sys,math; from fast import *; from rule import *; from t13 import DIR,out
rows=[]
for s in(0,1):
    st=paths(s,.004,34,1000,30)
    for i,df in enumerate((.01,.03,.1,.25)):
        for th in(0,4,12):
            w=World('reach',s,f'r{i}_{th}'); C=set(zip((w.P[:,0]>>4).tolist(),(w.P[:,2]>>4).tolist()))
            for (cx,cz,x,z,u,t,d) in st:
                if sum(abs(a[0]-cx)<9 and abs(a[1]-cz)<9 for a in st)>1 or max(cx,-cx,cz,-cz)>17: continue
                if i==0 and not int(d[0][7]*4): continue
                a,b=DIR(u); mx,mz=x+a,z+b; near=[(round(math.hypot(a*16+8-mx,b*16+8-mz),2)) for a,b in C if abs(a-cx)<5 and abs(b-cz)<5]; far=[round(math.hypot(a*16+8-mx,b*16+8-mz),2) for a in range(cx-4,cx+5) for b in range(cz-4,cz+5) if (a,b) not in C and -20<=a<20 and -20<=b<20]
                rows.append([df,th,s,cx,cz,len(near),max(near,default=''),min(far,default='')])
with open(out+r'\c5-reach.csv','w',newline='\n') as f:
    w=csv.writer(f,lineterminator='\n'); w.writerow('distance_factor,thickness,seed,cx,cz,chunks_cut,farthest_cut_from_section_1,nearest_uncut'.split(',')); w.writerows(rows)
for r in rows: print(r)
