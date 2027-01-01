import collections; from order import *
W=dict(df=.3,th=4.,hrf=1.,rot=0.); 
def load_(d): f=np.load(os.path.join(RUNS,'contents','0',d+'.npz')); return f['pos'],f['state'],[str(n) for n in f['names']]
def grid(d,R_):
    p,s,n=load_(d); G=np.full((R_*32,R_*32,384),255,np.uint8); G[p[:,0]+R_*16,p[:,2]+R_*16,p[:,1]+64]=s; return G,n+['?']*(255-len(n))+['stone']
for d,y,R_,sea in(('land',96,6,-64),('sea',96,6,110),('landaq',96,6,-64),('seaaq',96,6,110),('solidsea',100,8,110),('solidaq',100,8,110),('solidaqlow',100,8,-64)):
    G,n=grid(d,R_); M=worlds(0,R_,.02,y,3,dict(W,ys=3.),{}); print('==',d,'predicted path blocks',int(M.sum()))
    a=collections.Counter()
    for y in range(75,116):
        i,o=G[:,:,y+64][M[:,:,y+64]],G[:,:,y+64][~M[:,:,y+64]]
        f=lambda v:{n[k].replace('minecraft:',''):int(c) for k,c in zip(*np.unique(v,return_counts=True))}
        if (y>=90 and y<=112) or 'solid' in d and y%8==0: print('  y',y,'on a path',f(i),'| off',f(o))
