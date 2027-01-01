from t2 import *
K=[f'{k}{i}' for k in('trapezoid','biased_to_bottom','very_biased_to_bottom') for i in range(3)]
for s in(0,1):
    with open(out+rf'\c4-providers-seed{s}.csv','w',newline='\n') as f:
        w=csv.writer(f,lineterminator='\n'); w.writerow('provider,mean_x,mean_z,low,high,blocks'.split(','))
        for k in K:
            m=sorted((round(b[:,0].mean()+.5,2),round(b[:,2].mean()+.5,2),int(b[:,1].min()),int(b[:,1].max()),len(b)) for b in blobs('providers',s,k))
            w.writerows((k,)+r for r in m); y=np.array([(r[2]+r[3])/2 for r in m])+64
            print(s,k,len(m),np.percentile(y,[0,10,25,50,75,90,100]))
