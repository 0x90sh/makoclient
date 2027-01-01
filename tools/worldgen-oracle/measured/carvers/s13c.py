from s13 import *
for s,c,n in((1,(6,13),5),(0,(-6,-12),4)):
    a=next(q for q in paths(s,.3,26,1000,8) if (q[0],q[1])==c); d=a[6]; K=65536/(2*math.pi); yaw=float(F(F(a[4])*F(2*math.pi))); y64=a[4]*2*math.pi; rot=0.; ta=tb=0.
    print(s,c,'u',a[4])
    for i in range(n):
        print('  section',i+1,'sine index of direction %.5f'%(yaw*K),'cosine %.5f'%(yaw*K+16384),'rotation %.5f'%(rot*K),'cos %.5f'%(rot*K+16384))
        rot=.7*rot+tb*.05; yaw+=ta*.05; tb=.8*tb+(d[i][1]-d[i][2])*d[i][3]*2; ta=.5*ta+(d[i][4]-d[i][5])*d[i][6]*4
