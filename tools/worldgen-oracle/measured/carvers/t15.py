from t13 import *
def run(seeds):
    rows=[]; keep=[]
    for s in seeds:
        for dim,n in [(f'n{i}',i) for i in range(2,7)]+[(f'rot{i}',i) for i in range(1,5)]+[(f'th{i}',i) for i in range(2,5)]:
            for w in alone(f'sections-s{s}',s,dim,.3,24,n,1000,2,15):
                if not w[5]: print('nothing there',s,dim,w[0],w[1]); continue
                a,b=DIR(w[2]); good=[l for l in w[5] if l[3] and l[3][3]>0]
                if not good: continue
                for y,ca,o,f in w[5]: rows.append([dim,*w[0],w[1],y,len(ca)]+([round(float(v),4) for v in f] if f else ['']*4))
                keep.append((dim,n)+w)
    return rows,keep
if __name__=='__main__':
    rows,keep=run([int(a) for a in sys.argv[1:]])
    with open(out+r'\c5-lone-sections.csv','w',newline='\n') as f:
        w=csv.writer(f,lineterminator='\n'); w.writerow('setting,seed,cx,cz,section,dy,blocks,middle_dx,middle_dz,radius_sq,margin'.split(',')); w.writerows(rows)
    import collections; print(collections.Counter((k[0],k[3]) for k in keep))
