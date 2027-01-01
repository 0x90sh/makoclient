from core import *
M={"th":(0.0,1.0,4.0,8.0),"rot":(0.125,0.5,1.0,-0.5),"ys":(0.5,2.0,3.0,6.0),"hrf":(0.5,0.75,2.0),"vdf":(0.5,2.0),"vcf":(1.0,4.0),"ws":(2,3,16,100)}
for s in(0,1):
    tot=[0,0,0]
    for f,vs in M.items():
        o=[]
        for i,v in enumerate(vs):
            st=paths(s,.01,26,v if f=='ws' else 1,112); k=dict(th=2.); 
            if f!='ws': k[f]=v
            d=diff(world(st,16,112,**k),real(f'fields-s{s}',s,f'{f}{i}',16)); o.append(d[:2]); tot=[a+b for a,b in zip(tot,d)]
        print(s,f,vs,o,flush=True)
    print('seed',s,'all: missing, too many, cut',tot,flush=True)
