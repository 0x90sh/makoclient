from order import *
F0=dict(df=.02,th=1.,hrf=1.,ys=1.,rot=0.); N=384
def biased(b): return lambda r:-64+r.int(r.int(N-b)+b)
def very(b): return lambda r:-64+r.int(r.int(r.int(N-b)+b)+b)
def crop(G): G[:,:,:2]=False; G[:,:,-7:]=False; return G
if __name__=='__main__':
    for s in(0,1):
        for k,f in(('biased_to_bottom',biased),('very_biased_to_bottom',very)): print(s,k,[diff(crop(worlds(s,8,1.1,f(b),1,F0,{})),real('providers',s,f'{k}{i}',8)) for i,b in enumerate((1,10,100))],flush=True)
