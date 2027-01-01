"""The last check: three world seeds and settings that no search has seen. Written and committed before the data were opened."""
import sys; from order import *; from order2 import two
TRAP=two(1,0); FULL={'after direction':('rot','ys','th','df'),0:('hrf',)}
V=dict(ys=3.,rot=('u',-.125,.125),df=('u',.75,1.),hrf=('u',.75,1.),th=('t',0.,6.,TRAP))
X=dict(ys=('u',.5,5.),rot=('u',-.9,.7),df=('u',.2,1.3),hrf=('u',.3,2.5),th=('u',1.,9.),vdf=1.4,vcf=1.7)
DIMS={'vanilla':(16,.01,(10,67),3,V,-56),'often':(12,.05,(10,67),3,V,-56),'strange':(12,.03,(-50,290),5,X,31)}
if __name__=='__main__':
    total=0
    for s in (int(a) for a in sys.argv[1:]):
        for dim,(R_,p,y,ws,f,lava) in DIMS.items():
            G=worlds(s,R_,p,y,ws,f,FULL); G[:,:,:2]=False; G[:,:,384-7:]=False
            z=np.load(os.path.join(RUNS,'check',str(s),dim+'.npz')); q=z['pos']; n=[str(a) for a in z['names']]; st=np.array([n[k] for k in z['state']]); B=np.zeros_like(G); B[q[:,0]+R_*16,q[:,2]+R_*16,q[:,1]+64]=True
            want=np.where(q[:,1]<=lava,'minecraft:lava[level=0]','minecraft:air'); d=diff(G,B); total+=d[0]+d[1]+int((st!=want).sum())
            print('seed',s,dim,'chunks',(2*R_)**2,'missing',d[0],'too many',d[1],'wrong kind',int((st!=want).sum()),'cut',d[2],'lava',int((q[:,1]<=lava).sum()),flush=True)
    print('wrong blocks in all',total)
