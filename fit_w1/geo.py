from g import *
turn={'NONE':0,'CLOCKWISE_90':1,'CLOCKWISE_180':2,'COUNTERCLOCKWISE_90':3}
def rot(x,z,r,px,pz):
    dx,dz=x-px,z-pz
    for _ in range(turn[r]): dx,dz=-dz,dx
    return px+dx,pz+dz
AIR={'minecraft:air','minecraft:cave_air','minecraft:void_air'}
def liquid(s): return s.startswith('minecraft:water') or s.startswith('minecraft:lava')
def top(b,x,z,floor=False):
    for y in range(b.b[4],b.b[1]-1,-1):
        s=b.at(x,y,z)
        if s in AIR or (floor and liquid(s)): continue
        return y+1
    return b.b[1]
