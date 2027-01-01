from lib import *
import csv
out=r'E:\mako\notes\wave1\sources-carvers\tables'
ns=(256,367,373,379,383,384)
def blobs(p,s,d):
    pos,st,_=load(p,s,d); k,l=comps(pos,3); o=np.argsort(l,kind='stable'); return np.split(pos[o],np.cumsum(np.bincount(l,minlength=k))[:-1])
def srt(b): return b[np.lexsort((b[:,1],b[:,2],b[:,0]))]
def run(s,probe='heights',pre='a'):
    groups={}
    for n in ns:
        for b in blobs(probe,s,f'{pre}{n}'):
            b=srt(b); groups.setdefault(b[:,[0,2]].tobytes(),{}).setdefault(n,[]).append(b)
    rows=[]
    for g in groups.values():
        if any(len(v)>1 for v in g.values()): continue
        f=next(iter(g.values()))[0]
        # lowest and highest block: the middle height is (lo+hi)/2
        mid={n:(v[0][:,1].min()+v[0][:,1].max())/2 for n,v in g.items()}
        rows.append([len(f)]+[round(f[:,i].mean()+.5,3) for i in(0,2)]+[int(x) for i in(0,2) for x in(f[:,i].min(),f[:,i].max())]+[int(f[:,1].max()-f[:,1].min())+1]+[mid.get(n,'') for n in ns])
    rows.sort(key=lambda r:(r[3],r[5])); return rows
if __name__=='__main__':
  for s in(0,1):
    rows=run(s); full=[r for r in rows if all(v!='' for v in r[8:])]
    with open(out+rf'\c3-heights-seed{s}.csv','w',newline='') as f:
        w=csv.writer(f); w.writerow('blocks,mean_x,mean_z,min_x,max_x,min_z,max_z,tall'.split(',')+[f'mid_y_of_{n}' for n in ns]); w.writerows(rows)
    print(s,len(rows),len(full))
    for r in full[:8]: print(r)
