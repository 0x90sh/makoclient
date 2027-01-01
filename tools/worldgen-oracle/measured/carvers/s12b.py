from core import *
s=0; st=paths(0,.3,26,1000,8); b=lambda d:real('sections-s0',0,d,24)
print('five sections, along the line (stays of the turn, missing, too many):'); B=b('n5')
for k in np.arange(.3,1.21,.1): print(round(float(k),2),diff(world(st,24,5,th=1.,hrf=4.,ys=2.,reach=3,pd=np.array([1,2,3,k,1.5-k,1,.1])),B)[:2],end=' ',flush=True)
print('\none section, rotation 0.5:',diff(world(st,24,1,th=1.,hrf=4.,ys=2.,reach=3,rot=.5),b('rot1')))
B=b('rot2'); print('two sections, rotation 0.5, by what stays of the rotation:')
for m in np.arange(.3,1.21,.1): print(round(float(m),2),diff(world(st,24,2,th=1.,hrf=4.,ys=2.,reach=3,rot=.5,pd=np.array([1,2,3,1.5-m,m,1,.1])),B)[:2],end=' ',flush=True)
