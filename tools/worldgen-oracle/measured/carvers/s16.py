from core import *
o=[]
for s in(0,1):
    st=paths(s,.01,40,1,260)
    for d,n in(('base',112),('df2',224)): o.append(diff(world(st,16,n,th=2.),real(f'fields-s{s}',s,d,16))[:2])
print('angles',['64 bits','32 bits, 0.05 x','32 bits, 0.1 and 0.2'][ANG],'product in',64 if int(os.environ['TRIG'])&1 else 32,'bits: seed 0 n 112, 224, seed 1 n 112, 224:',o)
