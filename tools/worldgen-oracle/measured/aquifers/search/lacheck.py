"""Job lava: reading point, limit, border."""
import sys
from lvfit import *; import lvfit
lvfit.lava((('la_x',-2,1.0),('la_z',-2,1.0)),-20)
t=T('la_edge2'); u=T('la_edge0')
for n in range(8,12):
    t=T(f'la_top{n}'); q=vis(t)&(t[:,4]==-n); print('surface',-n,'centres at that level: lava',int((q&(t[:,6]>0)).sum()),'marker',int((q&(t[:,5]>0)).sum()))
for n in (8,9,10,11,20):
    t=T(f'la_sea{n}'); q=vis(t)&(t[:,4]==-n); print('sea level',-n,'centres at it: lava',int((q&(t[:,6]>0)).sum()),'marker',int((q&(t[:,5]>0)).sum()))
