"""SHA-256 of every table of the notes, with the run it was made from (runs.json beside the tables)."""
import hashlib,json,os,sys
T='E:/mako/notes/wave1/sources-aquifers/tables/'; runs=json.load(open(T+'runs.json')); out=['# SHA-256, file, GitHub runs it was made from. The tables hold blocks of the real server and are not in the repository.']
for f in sorted(os.listdir(T)):
    if f!='runs.json': out.append(f"{hashlib.sha256(open(T+f,'rb').read()).hexdigest()}  {f}  {runs[f]}")
open('E:/mako/fresh/aquifers/tools/worldgen-oracle/measured/aquifers/tables.sha256','w',newline='\n').write('\n'.join(out)+'\n'); print(len(out)-1,'tables')
