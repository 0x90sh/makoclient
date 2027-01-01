from s13 import *
for s,dim,n,k in((1,'n5',5,{}),(0,'th3',3,dict(th=4.,vcf=2.)),(0,'th4',4,dict(th=4.,vcf=2.))):
    st=paths(s,.3,26,1000,8); A=world(st,24,n,hrf=4.,ys=2.,centre=1,**k); B=real(f'sections-s{s}',s,dim,24); th=k.get('th',1.); vcf=k.get('vcf',0.)
    for X,Z,Y in np.argwhere(A!=B):
        x,z,y=X-384,Z-384,Y-64; print(s,dim,(x,y,z),'real is cut' if B[X,Z,Y] else 'real is not cut','corner in chunk',(x&15,z&15))
        for a in st:
            if max(abs(a[2]-x),abs(a[3]-z))>40: continue
            L=np.zeros((50,3)); G=np.zeros((1,1,384),bool); off=np.zeros((41,41),bool)
            path(G,x,z,-64,a[2],100,a[3],float(F(F(a[4])*F(2*math.pi))),0.,np.asarray(a[5],F),np.asarray(a[6]),n,th,4.,2.,1.,vcf,1,3,1,off,PD,YD,SIN,L)
            for i in range(n):
                px,py,pz=L[i]; sz=1.5+th*math.sin(math.pi*i/n); Rh=sz*4; V=sz*2*(.75+.25*a[6][i][0])*(1+vcf*(1-abs(1-2*i/n))); w=float(F(a[5][y-1+64]))
                e=((x+.5-px)**2+(z+.5-pz)**2)/Rh**2; h=(y-.5-py)/V; v=e*w*w+h*h/6; dist=math.hypot((x>>4)*16+8-px,(z>>4)*16+8-pz)
                if abs(v-1)<.02 or abs(e-1)<.02: print('    path',a[:2],'section',i+1,'left out' if a[6][i][7]<.25 else '','value %.7f  e %.6f h/V %.5f  top layer y<= %.4f  dist-limit %.4f'%(v,e,h,py+V,dist**2-((18+th)**2+(n-i)**2)))
