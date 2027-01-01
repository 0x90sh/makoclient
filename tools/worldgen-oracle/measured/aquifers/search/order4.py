import sys; sys.argv=['x','none',"()"]
import io,contextlib
with contextlib.redirect_stdout(io.StringIO()):
    from low import *
import itertools
a_,b_=OFF.index((-16,0)),OFF.index((16,0)); says=[0,0]
for D,seeds in(('../run7/aquifer-check2-53202541854',(987654321987,-31337,20260606)),('../run9/aquifer-check3-53205183099',(5577006791947779410,-8674665223082153551,31))):
    for i,seed in enumerate(seeds):
        F,lev,P,fl,top,bot,a,l,wr,e=centres_of(D,i,seed,'ck_c',-20,C); cy=F[:,1]; say=np.where((a>0)&(l==0),1,np.where((l>0)&(a==0)&(top<-54),2,np.where((a+l==0)&(bot<-20),2,0))); f=(P<cy+4)&(P+8<-20); f[0]|=cy-P[0]>20; k=np.where(P+8<-54,2,1)
        q=(say>0)&f[a_]&f[b_]&(k[a_]!=k[b_])&~f[:min(a_,b_)].any(0); says[0]+=int((say[q]==k[a_][q]).sum()); says[1]+=int((say[q]==k[b_][q]).sum())
print('(-16, 0) and (16, 0) disagree and nothing before them fires: the first is right',says[0],'the second',says[1])
