"""Every world recorded so far against the rules (marker worlds with our own noises)."""
import glob,re
from model import *
R='../run4/aquifer-read-53197146344/w1/'; Fi='../run5/aquifer-fine-53200299769/w1/'; La='../run6/aquifer-lava-53201060250/w1/'
def grad(a,b): return lambda y:a+np.clip((y-244)/64,0,1)*(b-a)
Z={}
def w(path,sea=2031,**k): Z[path]=(sea,k)
w(R+'rf1',flood=(.6,1.,-5)); w(R+'rf2',flood=(.6,.6,-7)); w(R+'rs1',flood=.6,spread=(0,1.5,-5)); w(R+'rs2',flood=.6,spread=(0,4.,-6)); w(R+'rs3',flood=.6,spread=(0,1.,-8))
w(R+'rl1',flood=.6,lava=(0,1.2,-6)); w(R+'rl2',flood=.6,spread=(0,1.5,-5),lava=(0,1.,-5)); w(R+'rl3',63,flood=(.6,1.,-5),spread=(0,1.5,-5),lava=(0,1.,-7))
w(R+'cf1',flood=(0,1.6,-5),surface=300.); w(R+'cf2',63,flood=(0,1.6,-5),surface=100.); w(R+'cf3',-20,flood=(0,1.6,-5),surface=200.)
w(R+'ps1',flood=-10.,surface=(150.,100.,-6)); w(R+'ps2',flood=-10.,surface=(150.,60.,-4)); w(R+'ps3',120,flood=.1,surface=(150.,100.,-6))
w(R+'cl1',flood=10.,erosion=(0,1.3,-6),depth=(.5,1.5,-5)); w(R+'cl2',flood=10.); w(R+'se1',-10,flood=(.6,1.,-5)); w(R+'se2',-60,flood=(.6,1.,-5))
w(Fi+'lv3',-20,flood=10.,lava=(0,1.5,-5)); w(Fi+'ln1',flood=(grad(.4,-.8),.03,-4),surface=300.); w(Fi+'ln2',flood=(grad(.8,-.3),.03,-4),surface=300.); w(Fi+'ln3',flood=(grad(.4,-.8),.15,-4),surface=(300.,8.,-5)); w(Fi+'ln4',flood=(grad(.8,-.3),.15,-4),surface=(300.,8.,-5)); w(Fi+'ln5',flood=(0,1.6,-5),surface=(300.,60.,-5))
for a,fl in(('sw1',-10.),('sw3',.35)): w(Fi+a,100,flood=fl,surface=(100.,60.,-6))
for a,fl in(('sw2',-10.),('sw4',.35),('sw5',(0,1.6,-5))): w(Fi+a,100,flood=fl,surface=(100.,20.,-5))
w(Fi+'lm1',-1000,flood=.6,surface=(200.,60.,-5)); w(Fi+'lm2',-1000,flood=.6,spread=4.,surface=(200.,60.,-5)); w(Fi+'cm1',flood=-10.,surface=(150.,60.,-5),erosion=(0,1.3,-6),depth=(.5,1.5,-5)); w(Fi+'cm2',flood=10.,erosion=(-.225,.02,-6),depth=(.9,.05,-5)); w(Fi+'fl1',flood=(.4,.02,-5)); w(Fi+'fl2',flood=(.8,.02,-5))
w(Fi+'lv1',-1000,flood=.6,spread=(0,1.5,-5),lava=(0,1.,-5)); w(Fi+'lv2',-1000,flood=.6,spread=(0,8.,-5),lava=(0,1.,-6)); w(Fi+'lv4',-1000,flood=.6,spread=(0,8.,-5),lava=1.)
for s in(8,9,10,11,20): w(La+f'la_sea{s}',-s,flood=10.,lava=1.)
for s in(8,9,10,11): w(La+f'la_top{s}',-1000,flood=.6,lava=1.,surface=-float(s))
NAME=dict(flood='floodedness',surface='preliminary'); tot=0
for path,(sea,k) in Z.items():
    nm=os.path.basename(path); e={}
    for a in('flood','spread','lava','erosion','depth','surface'):
        q=k.get(a,2000. if a=='surface' else 0.)
        if isinstance(q,tuple):
            c,f,o=q
            if callable(c): g=n(SEED,f'{nm}_{NAME.get(a,a)}',0.,f,o); e[a]=(lambda c,g:lambda x,y,z:c(y)+g(x,y,z))(c,g)
            else: e[a]=n(SEED,f'{nm}_{NAME.get(a,a)}',c,f,o,a=='surface')
        else: e[a]=const(q)
    v,m,o,I,F,lev=world(path+'.npz',SEED,sea,**e); flow=0; s=v==3; bad=~s&(v!=m); tot+=int((~s).sum()); print(nm,'stone',int(s.sum()),'WRONG',int(bad.sum()),flush=True)
    if bad.any(): q=np.argwhere(bad)[[0,-1]]; print('    ',[(int(a)+o[1],int(b),int(c),int(v[a,b,c]),int(m[a,b,c]),F[I[a,b,c]].tolist(),int(lev[I[a,b,c]])) for a,b,c in q])
print('blocks compared',tot)
