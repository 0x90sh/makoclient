import sys
from r1 import *; import r1, hmodern
S=-987654321012345; M=np.uint64(M48)
for i in range(2):
    tot,res=hmodern.run(S,f'mako:check_{i}',f'r1_modern_{i}',[('arithmetic','lo xor')]); print('modern',i,tot,res)
    ch,k=table(f'r1_legacy_{i}'); T=np.uint64((Java(Java(S).long()^(jhash(f'mako:check_{i}')&M64)).long()^A)&M48); y=np.arange(256)[:,None,None]-64; bad=tot=0
    for n,c in enumerate(ch):
        x=int(c[0])*16+np.arange(16)[None,None,:]; z=int(c[1])*16+np.arange(16)[None,:,None]; h=hmodern.posnum(x,y,z,'arithmetic')&M
        d=(((h^T)*np.uint64(A)+np.uint64(11))&M)>>np.uint64(40); bad+=int((d!=k[n]).sum()); tot+=d.size
    print('legacy',i,tot,'wrong',bad)
