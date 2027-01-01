import sys,csv
from s2 import *
for job,probe,seeds in (('states-a','states',(0,1)),('states-b','states',(2,-1)),('states-c','states',(12345678901234567,)),('states_far','states_far',(0,1))):
    for s in seeds:
        try: rows=marks(job,s)
        except FileNotFoundError: print(job,s,'not there'); continue
        with open(rf'E:\mako\notes\wave1\sources-carvers\tables\c3-{probe}-seed{s}.csv','w',newline='\n') as f:
            w=csv.writer(f,lineterminator='\n'); w.writerow(['mean_x','mean_z']+[f'{e}_{k}x{m}' for k,m in LISTS for e in('low','high')]); w.writerows(rows)
        print(job,s,len(rows),rows[0])
