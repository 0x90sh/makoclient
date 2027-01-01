import sys; from core import *
for s in(0,1):
    st=[a for a in paths(s,.01,40,1,260)]
    for dim,df in(('df0',.25),('df1',.5),('base',1.),('df2',2.)):
        B=real(f'fields-s{s}',s,dim,16); r=[]
        for n in range(int(104*df),int(122*df)+1,1 if df<2 else 2): r.append((sum(diff(world(st,16,n,th=2.),B)[:2]),n))
        r.sort(); print(s,dim,df,len(st),'starts; wrong blocks, sections:',r[:5],'cut',int(B.sum()),flush=True)
