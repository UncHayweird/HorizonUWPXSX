# Draws the launcher background (voxel synthwave: square sun, cube hills, cube palms).
# Writes hero.svg in the current folder; render it to PNG with any browser at 1280x720.
import random, math
random.seed(7)
W,H=1280,720; HY=380; CX=640; F=900; CAMH=2.2
o=[]
o.append(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}">')
o.append('''<defs>
<linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#05010d"/><stop offset=".75" stop-color="#14031f"/><stop offset="1" stop-color="#3a0620"/></linearGradient>
<radialGradient id="neb" cx=".5" cy=".55" r=".5"><stop offset="0" stop-color="#ff2a3d" stop-opacity=".55"/><stop offset=".5" stop-color="#a0102a" stop-opacity=".25"/><stop offset="1" stop-color="#a0102a" stop-opacity="0"/></radialGradient>
<linearGradient id="sun" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffe45c"/><stop offset=".45" stop-color="#ffa62b"/><stop offset=".8" stop-color="#ff3d6e"/><stop offset="1" stop-color="#e0148c"/></linearGradient>
<linearGradient id="floor" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#7b3fe0"/><stop offset=".35" stop-color="#3b1477"/><stop offset="1" stop-color="#0a0216"/></linearGradient>
<linearGradient id="refl" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ff3d6e" stop-opacity=".55"/><stop offset="1" stop-color="#2bff88" stop-opacity="0"/></linearGradient>
<filter id="glow" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="3"/></filter>
<filter id="haze" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="40"/></filter>
</defs>''')
o.append(f'<rect width="{W}" height="{HY}" fill="url(#sky)"/>')
o.append(f'<ellipse cx="{CX}" cy="250" rx="420" ry="260" fill="url(#neb)"/>')
for _ in range(260):
    x=random.uniform(0,W); y=random.uniform(0,HY); s=random.choice([1,1,1,2,2,3])
    op=random.uniform(.3,1)
    o.append(f'<rect x="{x:.0f}" y="{y:.0f}" width="{s}" height="{s}" fill="#fff" opacity="{op:.2f}"/>')
# square sun
S=300; sx=CX-S/2; sy=HY-S+10
o.append(f'<rect x="{sx-30}" y="{sy-30}" width="{S+60}" height="{S+60}" fill="#ff2a5a" opacity=".45" filter="url(#haze)"/>')
o.append('<clipPath id="sunc">')
y=sy; band=0
cut=sy+S*0.42
rects=[]
yy=sy
rects.append((sy,cut))
yy=cut; g=3; b=18
while yy<sy+S:
    yy+=g; e=min(yy+b,sy+S); rects.append((yy,e)); yy=e; g+=1.6; b=max(5,b-2.2)
for a,e in rects: o.append(f'<rect x="{sx}" y="{a:.1f}" width="{S}" height="{e-a:.1f}"/>')
o.append('</clipPath>')
o.append(f'<rect x="{sx}" y="{sy}" width="{S}" height="{S}" fill="url(#sun)" clip-path="url(#sunc)"/>')
# floor
o.append(f'<rect y="{HY}" width="{W}" height="{H-HY}" fill="url(#floor)"/>')
o.append(f'<rect x="{sx}" y="{HY+4}" width="{S}" height="230" fill="url(#refl)" opacity=".7"/>')
def P(X,Y,Z): return (CX+F*X/Z, HY+F*(CAMH-Y)/Z)
lines=[]
for z in [1.6*1.0+i*0.9 for i in range(60)]:
    if z<1.2: continue
    yv=HY+F*CAMH/z
    if yv>H: continue
    lines.append(f'<line x1="0" y1="{yv:.1f}" x2="{W}" y2="{yv:.1f}"/>')
for x in range(-60,61):
    x0,y0=P(x,0,1.25); x1,y1=P(x,0,200)
    lines.append(f'<line x1="{x0:.1f}" y1="{y0:.1f}" x2="{x1:.1f}" y2="{y1:.1f}"/>')
o.append('<g stroke="#e06bff" stroke-width="1.6" opacity=".85">'+''.join(lines)+'</g>')
o.append('<g stroke="#ff9bff" stroke-width="5" opacity=".35" filter="url(#glow)">'+''.join(lines[:12])+'</g>')
# voxel mountains near horizon
peaks=[(random.uniform(-45,45),random.uniform(100,170),random.uniform(5,12),random.uniform(9,16)) for _ in range(14)]
def h(x,z):
    v=0
    for px,pz,ph,r in peaks:
        d2=((x-px)**2+((z-pz)/3)**2)/(r*r/2)
        v+=ph*math.exp(-d2*2)
    if abs(x)<3: v*=0.25
    return int(round(v))
cols=[]
for z in range(180,90,-2):
    for x in range(-50,50):
        hh=h(x,z)
        if hh>0: cols.append((z,x,hh))
cols.sort(key=lambda c:(-c[0],-abs(c[1])))
faces=[]
U=2
for z,x,hh in cols:
    X0,X1=x*U,x*U+U; Z0=z; Z1=z+2
    pts=lambda q:' '.join(f'{a:.1f},{b:.1f}' for a,b in q)
    front=[P(X0,0,Z0),P(X1,0,Z0),P(X1,hh,Z0),P(X0,hh,Z0)]
    top=[P(X0,hh,Z0),P(X1,hh,Z0),P(X1,hh,Z1),P(X0,hh,Z1)]
    if x>0: side=[P(X0,0,Z0),P(X0,0,Z1),P(X0,hh,Z1),P(X0,hh,Z0)]
    else: side=[P(X1,0,Z0),P(X1,0,Z1),P(X1,hh,Z1),P(X1,hh,Z0)]
    op=max(.55,1-(z-90)/150)
    s=f'<g opacity="{op:.2f}"><polygon points="{pts(side)}" fill="#1a0838"/><polygon points="{pts(front)}" fill="#2a0d5c"/>'
    for k in range(1,hh):
        a=P(X0,k,Z0); b=P(X1,k,Z0); s+=f'<line x1="{a[0]:.1f}" y1="{a[1]:.1f}" x2="{b[0]:.1f}" y2="{b[1]:.1f}"/>'
    if hh<CAMH: pass
    s+=f'<polygon points="{pts(top)}" fill="#5a2bb0"/></g>'
    faces.append(s)
o.append('<g stroke="#4fd8ff" stroke-width=".9" stroke-linejoin="round">'+''.join(faces)+'</g>')
o.append(f'<rect y="{HY-1}" width="{W}" height="2" fill="#ff9bff" opacity=".6"/>')

CROWN="""
......##....##......
...######..######...
.########..#########
##...#########...###
#...############...#
...###.######.###...
..##..###..###..##..
.##...##....##...##.
.#...##......##...#.
.....#........#.....
....##........##....
"""
def palm(bx,by,px,flip,h=24):
    cells=set()
    x,y=bx,by
    for i in range(h):
        cells|={(x,y),(x+1,y)}
        if i in (6,11,15,18,20): x+=1
        y-=1
    cells|={(bx-1,by),(bx+2,by),(bx-2,by),(bx+3,by),(bx-1,by-1),(bx+2,by-1)}
    rows=CROWN.strip('\n').split('\n')
    ox=x-len(rows[0])//2+1; oy=y-3
    for r,line in enumerate(rows):
        for c,ch in enumerate(line):
            if ch=='#': cells.add((ox+c,oy+r))
    d=px*0.3
    cs=sorted(((2*bx+1-a) if flip else a,b) for a,b in cells)
    cs.sort(key=lambda c:(-c[1], c[0] if not flip else -c[0]))
    back='';front=''
    for a,b in cs:
        X=a*px;Y=b*px
        back+=f'<polygon points="{X:.1f},{Y:.1f} {X+d:.1f},{Y-d:.1f} {X+px+d:.1f},{Y-d:.1f} {X+px+d:.1f},{Y+px-d:.1f} {X+px:.1f},{Y+px:.1f} {X+px:.1f},{Y:.1f}" fill="#1a0838"/>'
        front+=f'<rect x="{X:.1f}" y="{Y:.1f}" width="{px:.1f}" height="{px:.1f}" fill="#2a0d5c"/>'
    return '<g stroke="#4fd8ff" stroke-width=".9" stroke-linejoin="round">'+back+front+'</g>'
o.insert(2,'<defs><filter id="rim" x="-20%" y="-20%" width="140%" height="140%"><feMorphology in="SourceAlpha" operator="dilate" radius="1.5" result="d"/><feFlood flood-color="#ff4fa3" flood-opacity=".75"/><feComposite operator="in" in2="d" result="r"/><feMerge><feMergeNode in="r"/><feMergeNode in="SourceGraphic"/></feMerge></filter></defs>')
o.append(palm(6,44,14,False,30))
o.append(palm(86,44,14,True,27))
o.append(palm(30,42,9,False,22))
o.append('</svg>')
open('hero.svg','w').write('\n'.join(o))
