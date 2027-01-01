from core import *
R_=24; s=0; st=paths(s,.3,26,1000,8); B=real('sections-s0',0,'n3',24)
def t(yd): return diff(world(st,24,3,th=1.,hrf=4.,ys=2.,reach=3,yd=np.array(yd)),B)[:2]
for c in(3.6,3.8,3.9,3.95,4.,4.05,4.1,4.2,4.4): print('size %.4f'%(c*.05),t([4,5,6,.5,1,.05,c]),flush=True)
