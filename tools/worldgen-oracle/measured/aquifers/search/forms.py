import math, numpy as np
f32=lambda v: float(np.float32(v))
def border(a,b):
    """Ways to write the line from a (d = -8) to b (d = 56)."""
    return {
     'a+u(b-a)':lambda d:a+(d+8)/64*(b-a), 'b+t(a-b), t from the top':lambda d:b+(64-(d+8))/64*(a-b), 'b+t(a-b), t=(d+8-64)/(0-64)':lambda d:b+((d+8-64)/(0-64))*(a-b),
     '(1-u)a+ub':lambda d:(1-(d+8)/64)*a+(d+8)/64*b, 'a+(d+8)s':lambda d:a+(d+8)*((b-a)/64), 'a+(d+8)(b-a)/64':lambda d:a+(d+8)*(b-a)/64, 'b+(d-56)s':lambda d:b+(d-56)*((b-a)/64),
     'float32 a+u(b-a)':lambda d:f32(a)+(d+8)/64*(f32(b)-f32(a)), 'float32 b+t(a-b)':lambda d:f32(b)+(64-(d+8))/64*(f32(a)-f32(b)), 'start value':lambda d:(a*64+(d+8)*(b-a))/64}
step={'x/0.3':lambda x:math.floor(x/.3)*3,'x*10/3':lambda x:math.floor(x*10/3)*3,'(10x)/3.0 as 10*(x/3)':lambda x:math.floor(10*(x/3))*3,'x*(10/3)':lambda x:math.floor(x*(10/3))*3}
if __name__=='__main__':
    for nm,a,b in(('first',-.8,.4),('second',-.3,.8)):
        F=border(a,b); print(nm,{k:repr(f(40)) for k,f in F.items()})
        g={}
        for d in range(4,56): g.setdefault(d,sorted({f(d) for f in F.values()}))
        print('   different values per d',{d:len(v) for d,v in g.items()})
    xs=[round(.3*k,10) for k in range(-40,41)]; xs+=[np.nextafter(x,9) for x in xs]+[np.nextafter(x,-9) for x in xs]
    diff=[float(x) for x in xs if len({f(x) for f in step.values()})>1]; print(len(diff),[(x,[f(x) for f in step.values()]) for x in diff][:12])
