import pickle,sys
with open(r'E:\mako\notes\wave1\sources-carvers\tables\k3-starts.csv','w',newline='\n') as f:
    f.write('seed,cx,cz,draws of the heights of all starts\n')
    for s in [int(a) for a in sys.argv[1:]]:
        for c,(h,v) in sorted(pickle.load(open(f'k6-{s}.pkl','rb')).items()): f.write(f"{s},{c[0]},{c[1]},{' '.join(map(str,h))}\n")
