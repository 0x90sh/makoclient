import csv,numpy as np
from rule import *
R=[r for r in csv.DictReader(open(r'E:\mako\notes\wave1\sources-carvers\tables\c5-first-marks.csv')) if r['setting']=='tiny11']
def after(r,skip=0):
    g=chunk_random(int(r['seed']),0,int(r['cx']),int(r['cz'])); g.next(1); g.int(16); g.int(16)
    for _ in range(skip): g.next(1)
    return g
on=[r for r in R if r['mean_dx']]
for o in(0.0,0.5):
    dx=np.array([float(r['mean_dx']) for r in on])-o; dz=np.array([float(r['mean_dz']) for r in on])-o
    th=np.arctan2(dz,dx); wgt=np.hypot(dx,dz); res=[]
    for k in range(10):
        for f in('float','double','8','16','360'):
            u=np.array([after(r,k).float() if f=='float' else after(r,k).double() if f=='double' else after(r,k).int(int(f))/int(f) for r in on])
            for m in np.arange(-4,4.5,.5):
                if m==0: continue
                e=np.exp(1j*(th-2*np.pi*m*u)); R0=abs(e.mean()); phi=np.angle(e.mean()); d=np.angle(e*np.exp(-1j*phi))
                res.append((round(float(R0),4),k+1,f,float(m),round(float(phi/2/np.pi),4),round(float(np.degrees(abs(d).max())),1),round(float(abs(d*wgt).max()),2)))
    res.sort(reverse=True); print('start +',o); [print('  mean length %s draw %s as %s x %s turns + %s turns, largest error %s deg, %s blocks'%q) for q in res[:5]]
print('distance of the middle from the start',np.percentile(wgt,[0,10,50,90,100]))
print('--- the worst marks')
for o in(0.0,):
    for r in on:
        u=after(r).float(); t=2*np.pi*u; dx,dz=float(r['mean_dx']),float(r['mean_dz']); d=np.hypot(dx,dz); e=np.degrees(np.angle(np.exp(1j*(np.arctan2(dz,dx)-t))))
        if abs(e)>12: print(r['seed'],r['cx'],r['cz'],r['blocks'],'edges',r['min_dx'],r['max_dx'],r['min_dz'],r['max_dz'],'dist %.2f expected turn %.3f error %.0f along %.2f'%(d,u,e,dx*np.cos(t)+dz*np.sin(t)))
