M=(1<<48)-1
def s64(v):
    v&=(1<<64)-1
    return v-(1<<64) if v>>63 else v
class JR:
    def __init__(s,seed): s.s=(seed^0x5DEECE66D)&M
    def next(s,b):
        s.s=(s.s*0x5DEECE66D+0xB)&M; v=s.s>>(48-b)
        return v-(1<<b) if b==32 and v>>31 else v
    def int(s,n):
        if n&(n-1)==0: return (n*s.next(31))>>31
        while 1:
            b=s.next(31); v=b%n
            if b-v+n-1<1<<31: return v
    def long(s): return s64((s.next(32)<<32)+s.next(32))
    def float(s): return s.next(24)/(1<<24)
    def double(s): return ((s.next(26)<<27)+s.next(27))/(1<<53)
def seedof(t):
    try: return s64(int(t))
    except ValueError:
        h=0
        for c in t: h=(h*31+ord(c))&0xffffffff
        return h-(1<<32) if h>>31 else h
def large(seed,cx,cz):
    r=JR(seed); a,b=r.long(),r.long()
    return JR(s64(s64(cx*a)^s64(cz*b)^seed))
U=(1<<64)-1
def rotl(v,n): return ((v<<n)|(v>>(64-n)))&U
class XR:
    def __init__(s,v):
        v&=U; l=v^0x6a09e667f3bcc909; h=(l+0x9e3779b97f4a7c15)&U; A=0xbf58476d1ce4e5b9; B=0x94d049bb133111eb
        l=((l^(l>>30))*A)&U; h=((h^(h>>30))*A)&U; l=((l^(l>>27))*B)&U; h=((h^(h>>27))*B)&U
        s.l=l^(l>>31); s.h=h^(h>>31)
    def raw(s):
        l,h=s.l,s.h; n=(rotl((l+h)&U,17)+l)&U; h^=l
        s.l=rotl(l,49)^h^((h<<21)&U); s.h=rotl(h,28); return n
    def long(s):   # cubiomes xNextLongJ
        a=s.raw()>>32; b=s.raw()>>32
        if b>>31: b-=1<<32
        return s64((a<<32)+b)
    def int(s,n):  # cubiomes xNextIntJ
        if n&(n-1)==0: return (n*(s.raw()>>33))>>31
        while 1:
            b=s.raw()>>33; v=b%n
            if b-v+n-1<1<<31: return v
    def float(s): return (s.raw()>>40)/(1<<24)
def population(seed,x,z):   # cubiomes getPopulationSeed, 1.18+
    r=XR(seed); a=r.long()|1; b=r.long()|1
    return s64((x*a+z*b)&U)^seed
