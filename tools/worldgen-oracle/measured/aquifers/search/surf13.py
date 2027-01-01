from surfmap import *
OFF=[(a,b) for a in(-32,-16,0,16) for b in(-16,0,16)]+[(-48,0)]
def dmin(nm,t,rnd=4,sub=0,off=OFF,fl=False,base=150.):
    f,o=spec[nm]; nz=one(SEED,f'{nm}_preliminary',o); best=np.full(len(t),1e9); cols=[]
    for a,b in off:
        X,Z=(t[:,0]+a)//rnd*rnd+sub,(t[:,2]+b)//rnd*rnd+sub; p=base+f*many(*nz,X.astype(float),np.zeros(len(t)),Z.astype(float)); cols.append(np.floor(p) if fl else p)
    return np.array(cols)
if __name__=='__main__':
    # every rounding of the column
    for rnd in (1,2,4,8,16):
        for sub in range(rnd): 
            e=[];s=[]
            for nm in('ps1','ps2'):
                z=np.load(f'{nm}.npz'); t=z['t'].astype(np.int64); k=t[:,1]>-40; d=dmin(nm,t,rnd,sub).min(0)-t[:,1]; e.append(d[z['E']&k].min()); s.append(d[z['S']&k].max())
            if max(s)-min(e)<3: print('round',rnd,sub,'S up to',s,'E from',e)
    for nm in('ps1','ps2'):
        z=np.load(f'{nm}.npz'); t=z['t'].astype(np.int64); k=t[:,1]>-40; d=dmin(nm,t,fl=True).min(0)-t[:,1]; print(nm,'whole numbers (floor): S up to',d[z['S']&k].max(),'E from',d[z['E']&k].min()); 
        # is every column needed?
        for q in range(13):
            o=[c for i,c in enumerate(OFF) if i!=q]; dd=dmin(nm,t,off=o).min(0)-t[:,1]; print('  without',OFF[q],'centres that become wrong',int(((dd>=4)&z['S']&k).sum()),end=';')
        print()
    # anything more? maximum map outside the 13, wide
    M=maps(160,16,4,0); idx=np.argsort(-M.ravel())[:16]; print([(int(-160+16*(i//21)),int(-160+16*(i%21)),round(float(M.ravel()[i]),2)) for i in idx])
