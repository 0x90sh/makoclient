"""The canyon rules found so far."""
from lcg import *
def chunk_random(seed,place,cx,cz):
    r=Random(seed+place); a=r.long(); b=r.long()
    return Random(((a*cx)^(b*cz)^(seed+place))&M)
