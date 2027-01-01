import numpy as np, os, glob
R=r'E:\mako\tmp\wave1\carvers\runs'
def load(probe,seed,dim):
    f=np.load(os.path.join(R,probe,str(seed),dim+'.npz')); return f['pos'],f['state'],list(f['names'])
def comps(pos,conn=1):
    """labels of connected groups; conn 1 = faces, 2 = edges, 3 = corners"""
    from scipy.sparse import coo_matrix
    from scipy.sparse.csgraph import connected_components
    if len(pos)==0: return 0,np.zeros(0,int)
    o=pos.min(0)-2; s=pos.max(0)-o+4
    k=lambda p:((p[:,0]-o[0]).astype(np.int64)*s[1]+(p[:,1]-o[1]))*s[2]+(p[:,2]-o[2])
    key=k(pos); order=np.argsort(key); sk=key[order]
    I=[];J=[]
    for dx in(-1,0,1):
        for dy in(-1,0,1):
            for dz in(-1,0,1):
                if (dx,dy,dz)<=(0,0,0) or abs(dx)+abs(dy)+abs(dz)>conn: continue
                t=k(pos+np.array([dx,dy,dz])); i=np.searchsorted(sk,t); i[i==len(sk)]=0
                ok=sk[i]==t; I.append(np.nonzero(ok)[0]); J.append(order[i[ok]])
    I=np.concatenate(I);J=np.concatenate(J)
    return connected_components(coo_matrix((np.ones(len(I),np.int8),(I,J)),shape=(len(pos),)*2),directed=False)
