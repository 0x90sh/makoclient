from common import *
for i in range(26):
    t=np.load(f'st/lava_{i}.npy'); out={}
    for r in t:
        x,y,z,top,low,nw,nl,na=r
        if y<-64: continue
        k=('lava' if nl and not nw else 'glass' if nw and not nl else 'both' if nw and nl else 'air'); lv=low if na and nw+nl else None
        out.setdefault((k,lv),[]).append(y)
    print(round(-1.25+.1*i,2),{f'{k} level {lv}':(min(v),max(v),len(v)) for (k,lv),v in sorted(out.items(),key=str) if (lv or 0)<70 and k!='air'})
