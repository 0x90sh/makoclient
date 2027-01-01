"""java.util.Random as its documentation writes it; jump(k) gives (a, c) so that k steps are s -> a s + c (k may be negative)."""
M=(1<<48)-1; A=0x5DEECE66D; C=0xB; AI=pow(A,-1,1<<48)
def jump(k):
    a,c=1,0
    for _ in range(abs(k)):
        if k>0: a,c=a*A&M,(c*A+C)&M
        else: a,c=a*AI&M,((c-C)*AI)&M
    return a,c
def scramble(s): return (s^A)&M
class Random:
    def __init__(s,seed): s.s=scramble(seed)
    def next(s,b): s.s=(s.s*A+C)&M; return s.s>>(48-b)
    def int(s,n):
        if n&-n==n: return (n*s.next(31))>>31
        while True:
            b=s.next(31); v=b%n
            if b-v+n-1<1<<31: return v
    def i32(s):
        v=s.next(32); return v-(1<<32) if v>>31 else v
    def long(s): h=s.i32(); l=s.i32(); return (h<<32)+l
    def float(s): return s.next(24)/(1<<24)
    def double(s): h=s.next(26); return ((h<<27)+s.next(27))/(1<<53)
