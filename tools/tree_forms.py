#!/usr/bin/env python3
"""Species architecture for the Taiwan understory broadleaves, montane conifers and areca palm.

Each species is a whorl/limb model with its own crown envelope, branch angle,
gravity sag, lateral shoots and spray orientation:

  hemlock      layered, flat-topped umbrella; horizontal foliage plates
  spruce       tall narrow spire; sweeping limbs with hanging branchlet curtains
  fir          upturned tips on stiff fans; full cone, spire and wind-pruned forms
  red_cypress  buttressed giant, broken top, few huge sinuous limbs, cloud pads
  hinoki       straight bole, staggered leaders and layered fans with hanging tips
  taiwania     columnar bole, high domed crown, pendulous whip branchlets
  pine_two     curved trunk, irregular flat-topped crown, upturned tufted tips
  pine_five    tiered whorls, broad cone, drooping long-needle tufts

Builders only author scaffold tubes and foliage *candidates* (point, axis,
normal, scale). The caller thins candidates to the triangle budget so every
species fills its envelope evenly instead of running out at the lower crown.
"""
from dataclasses import dataclass, field
import math

import numpy as np
from pxr import Gf

import gen_tree as gt

UP = np.array([0., 0., 1.])


def quat(axis, normal):
    """Rotation taking the prototype's +Y to `axis` and +Z towards `normal`."""
    y = gt.unit(np.asarray(axis, float))
    x = np.cross(y, normal)
    if np.linalg.norm(x) < 1e-4:
        x = np.cross(y, [1., 0., 0.])
    x = gt.unit(x)
    z = np.cross(x, y)
    # USD row-vector convention: the rows are the images of the basis vectors.
    m = Gf.Matrix3d(*x, *y, *z)
    return Gf.Quath(m.ExtractRotation().GetQuat())


def direction(azimuth, elevation):
    return np.array([math.cos(elevation)*math.cos(azimuth), math.cos(elevation)*math.sin(azimuth), math.sin(elevation)])


def curve(start, azimuth, length, elevation, steps=7, rng=None, wobble=0.):
    """Polyline whose elevation (radians) follows elevation(t) along its length."""
    points = [np.asarray(start, float)]
    for i in range(steps):
        t = (i+.5)/steps
        a = azimuth+(rng.uniform(-wobble, wobble) if rng else 0.)
        points.append(points[-1]+direction(a, elevation(t))*length/steps)
    return np.array(points)


def at(points, t):
    t = min(max(t, 0.), 1.)*(len(points)-1)
    i = min(int(t), len(points)-2)
    return points[i]+(points[i+1]-points[i])*(t-i), gt.unit(points[i+1]-points[i])


@dataclass
class Crown:
    rng: object
    body: object
    candidates: list = field(default_factory=list)
    variant: int = 1

    def limb(self, points, r0, r1, sides=5, shape=.8):
        n = len(points)
        self.body.tube(points, [r1+(r0-r1)*(1-i/(n-1))**shape for i in range(n)], sides)

    def spray(self, point, axis, normal, scale=1., weight=1.):
        self.candidates.append((np.asarray(point, float), gt.unit(axis), np.asarray(normal, float), scale, weight))

    def shoots(self, primary, length, *, t0, count, frac, spread, sag, normal,
               spacing, scale, radius=.008, tip=True, dangle=None, tilt=.25, roll=0.):
        """Alternate lateral shoots along `primary` with sprays along each."""
        rng = self.rng
        for k in range(count):
            t = t0+(1-t0)*(k+rng.uniform(.1, .9))/count
            p, d = at(primary, t)
            side = 1 if k % 2 else -1
            horizontal = gt.unit(np.cross(UP, d)) if abs(d[2]) < .97 else np.array([1., 0, 0])
            angle = spread*rng.uniform(.8, 1.15)
            lateral = gt.unit(d*math.cos(angle)+horizontal*side*math.sin(angle))
            L = length*frac*(1-.65*t)*rng.uniform(.75, 1.15)
            if L < .12:
                continue
            az = math.atan2(lateral[1], lateral[0])
            el0 = math.asin(max(-1, min(1, lateral[2])))
            pts = curve(p, az, L, lambda u: el0+sag*u, steps=4)
            self.limb(pts, radius, radius*.3, sides=4)
            n = max(1, int(L/spacing))
            for j in range(n):
                u = (j+.6)/n
                q, e = at(pts, u)
                if dangle is not None:
                    e = gt.unit(e+UP*dangle)
                twist = rng.uniform(-.45, .45)
                axis = gt.unit(e+horizontal*side*twist)
                nrm = normal(axis, side) if callable(normal) else normal
                nrm = gt.unit(np.asarray(nrm)+np.array([rng.uniform(-tilt, tilt) for _ in range(3)]))
                if roll:
                    # Shoots hold their needles in a V, not one flat ladder rung.
                    nrm = rotate(nrm, axis, (1 if j % 2 else -1)*roll*rng.uniform(.6, 1.2))
                self.spray(q, axis, nrm, scale*rng.uniform(.85, 1.12))
        if tip:
            q, e = at(primary, 1.)
            nrm = normal(e, 1) if callable(normal) else normal
            self.spray(q, e, nrm, scale*1.05)


def rotate(v, axis, angle):
    k = gt.unit(axis)
    return v*math.cos(angle)+np.cross(k, v)*math.sin(angle)+k*np.dot(k, v)*(1-math.cos(angle))


def trunk_path(H, rng, lean=(0., 0.), sinuous=0., steps=28):
    phase = rng.uniform(0, math.tau)
    pts = []
    for z in np.linspace(0, H, steps):
        t = z/H
        wob = sinuous*H*np.array([math.sin(t*5.1+phase), math.cos(t*3.7+phase*1.3), 0.])*t
        pts.append(np.array([lean[0]*H*t*t, lean[1]*H*t*t, z])+wob)
    return np.array(pts)


def along(path, z):
    zs = path[:, 2]
    i = int(np.clip(np.searchsorted(zs, z)-1, 0, len(zs)-2))
    f = (z-zs[i])/max(zs[i+1]-zs[i], 1e-6)
    return path[i]+(path[i+1]-path[i])*f


# Each limb is (insertion height, azimuth in degrees, reach, tip height).
# Heights span the live crown, reach is a fraction of its radius. The last
# metres of growth belong to the side shoots, not to the woody skeleton.
UNDERSTORY_LIMBS = {
    'shade_tree': (
        # Upright juvenile with short lower boughs.
        [(0, 18, .48, .19), (.08, 164, .56, .32), (.15, 275, .41, .36),
         (.21, 61, .61, .54), (.32, 206, .54, .58), (.38, 340, .48, .61),
         (.49, 120, .45, .73), (.57, 245, .37, .78), (.68, 40, .30, .87)],
        # Low fork. A long arm escapes to one side of the gap.
        [(0, 39, .78, .48), (.09, 212, .42, .26), (.17, 318, .60, .40),
         (.27, 124, .47, .54), (.32, 15, .73, .65), (.39, 248, .42, .60),
         (.50, 170, .43, .75), (.54, 66, .55, .77), (.66, 325, .34, .84)],
        # Broad, older tree with several unequal ascending limbs.
        [(0, 204, .75, .52), (.08, 66, .68, .59), (.15, 312, .60, .34),
         (.21, 142, .72, .45), (.27, 5, .74, .54), (.31, 254, .61, .60),
         (.41, 175, .66, .70), (.47, 89, .48, .86), (.54, 338, .59, .74),
         (.61, 221, .43, .83)],
    ),
    'suppressed': (
        # Slender and overtopped, a few surviving low sprays.
        [(0, 212, .34, .16), (.13, 48, .42, .34), (.26, 292, .38, .51),
         (.35, 148, .51, .61), (.47, 20, .42, .74), (.58, 237, .39, .80), (.64, 85, .36, .82)],
        # One-sided crown reaching out from under a neighbour.
        [(0, 61, .45, .20), (.12, 311, .51, .36), (.23, 17, .75, .54),
         (.35, 144, .32, .58), (.43, 272, .40, .69), (.51, 65, .67, .74),
         (.62, 358, .47, .84)],
        # Broken dominance with a high secondary leader and a lower shelf.
        [(0, 166, .60, .30), (.12, 16, .63, .41), (.18, 240, .58, .76),
         (.24, 93, .51, .49), (.34, 339, .57, .67), (.44, 160, .46, .69),
         (.53, 49, .47, .81), (.64, 299, .29, .86)],
    ),
}


def understory_crown(family, age, rng, body, trunk, clear, height, radius, dbh):
    """Build arched limbs, alternating forks and attached fans of leaves."""
    crown = Crown(rng, body)
    tall = family == 'suppressed'
    depth = height-clear
    scale = (1.23 if tall else 1.00) * (.95, 1., 1.04)[age]

    # The baker distributes its 1,800-face floor over unique geometry.
    # Keep enough radial detail on the taller exposed branches for the
    # penultimate prototype LOD to reach the spray-card threshold (<25%).
    shoot_sides, fork_sides = (8, 6) if tall else (5, 4)

    def fan(path, az, pitch, inner=False):
        # Each spray originates on the finite twig. Older leaves sag to
        # either side while the terminal bud turns back towards the light.
        count = 3 if tall else 4
        if tall and age == 2 and inner:
            count = 2
        sign = rng.choice((-1, 1))
        for j in range(count):
            tip = j == count-1
            t = 1. if tip else .17+.73*(j+rng.random()*.5)/(count-1)
            p, _ = at(path, t)
            sign *= -1
            yaw = az + (rng.uniform(-.16, .16) if tip else sign*rng.uniform(.53, 1.24))
            tilt = pitch + (rng.uniform(.08, .42) if tip else rng.uniform(-.52, .18))
            axis = direction(yaw, tilt)
            normal = rotate(UP, axis, rng.uniform(-.52, .52))
            crown.spray(p, axis, normal, scale*rng.uniform(.79, 1.13))

    def bough(path, az, count, thickness, high):
        for i in range(count):
            # Scatter attachment positions along each limb instead of
            # connecting all terminal twigs to one hub.
            t = .26+.74*(i+rng.uniform(.15, .85))/count
            p, _ = at(path, t)
            side = 1 if i % 2 else -1
            yaw = az+side*rng.uniform(.56, 1.43) if i<count-1 else az
            pitch = rng.uniform(-.14, .70)+.41*high
            length = scale*rng.uniform(.44, .78)*(1.20-.51*t)
            shoot = curve(p, yaw, length, lambda u: pitch+.40-.87*u, 5, rng, .17)
            r = thickness*(1-.55*t)
            crown.limb(shoot, r, .0016, sides=shoot_sides)
            fan(shoot[2:], yaw, pitch*.61-.28)
            # The inner fork fills the underside with shorter, older growth.
            q, _ = at(shoot, rng.uniform(.26, .56))
            fork_az = yaw-side*rng.uniform(.84, 1.62)
            fork_pitch = pitch-rng.uniform(.29, .87)
            fork = curve(q, fork_az, length*rng.uniform(.47, .78),
                         lambda u: fork_pitch+.26*u, 3, rng, .16)
            crown.limb(fork, r*.61, .0014, sides=fork_sides)
            fan(fork, fork_az, fork_pitch, inner=True)

    for start, degrees, reach, end in UNDERSTORY_LIMBS[family][age]:
        base = along(trunk, clear+depth*start)
        az = math.radians(degrees)+rng.uniform(-.13, .13)
        radial = direction(az, 0)
        lateral = np.cross(UP, radial)
        rise = (end-start)*depth
        run = radius*reach
        bow = rng.uniform(-.19, .19)*run
        # Steep at the collar, levelling off under the weight of the shoots.
        path = [base + radial*run*(.62*t+.38*t*t)
                + UP*rise*(t+.21*math.sin(math.pi*t))
                + lateral*(bow*math.sin(math.pi*t)+run*.035*math.sin(3*math.pi*t))
                for t in np.linspace(0, 1, 14 if tall else 10)]
        r = dbh*.5*(1-start)**.72*(.38+.62*(end-start))
        crown.limb(path, r, .002, sides=12 if tall else 8)
        count = (5 if tall else 8) + round(3*(reach-.45)+4*(end-start-.25))
        bough(path, az, count, min(.008, r*.54), end)
    # Shorter, more erect growth at the end of the main axis.
    for k in range(3):
        az = k*math.tau/3+rng.uniform(-.35, .35)
        base = along(trunk, trunk[-1, 2]-(2-k)*depth*.054)
        path = curve(base, az, scale*.45, lambda u: 1.16-.64*u, 5, rng, .14)
        crown.limb(path, .005, .0019)
        bough(path, az, 3, .003, 1.)
    if tall:
        # Only short remnants of the shaded-out juvenile limbs survive.
        for i in range(4+age):
            start = along(trunk, clear*(.39+.58*(i+rng.random())/(4+age)))
            length = rng.uniform(.09, .31)
            stub = curve(start, i*2.4, length, lambda u: .85-.89*u, 4, rng, .28)
            crown.limb(stub, length*.065, length*.018, sides=6)
    return [(p, quat(axis, normal), s) for p, axis, normal, s, _ in crown.candidates]


def competitive_crown(age, rng, body, trunk, clear, height, radius, dbh):
    """High canopy with a continuous leader, rising forks and rounded tips."""
    crown = Crown(rng, body)
    depth = height-clear
    # Start, bearing, reach and tip as fractions of the live crown (degrees
    # for bearing). Long forks carry several clusters at different heights.
    limbs = (
        # A light, upright tree growing through a narrow opening.
        [(0, 32, .48, .29), (.07, 185, .51, .47), (.15, 295, .42, .38),
         (.19, 82, .56, .64), (.26, 232, .54, .56), (.32, 351, .49, .65),
         (.37, 141, .54, .70), (.46, 270, .39, .78), (.51, 28, .42, .81),
         (.59, 184, .37, .87), (.68, 105, .29, .90)],
        # An extended sunward arm with shorter branches on the shaded side.
        [(0, 206, .58, .40), (.04, 43, .54, .32), (.12, 305, .55, .49),
         (.16, 146, .63, .55), (.23, 18, .65, .65), (.30, 252, .52, .61),
         (.33, 91, .59, .70), (.43, 178, .43, .72), (.48, 340, .58, .80),
         (.53, 276, .41, .81), (.62, 65, .42, .87), (.71, 201, .29, .89)],
        # Deep, asymmetric fork with a second high crown.
        [(0, 158, .68, .38), (.05, 324, .64, .54), (.14, 59, .63, .41),
         (.20, 232, .68, .56), (.25, 13, .66, .61), (.27, 135, .58, .72),
         (.35, 273, .52, .68), (.41, 82, .55, .77), (.46, 198, .52, .76),
         (.51, 352, .49, .83), (.61, 243, .39, .85), (.65, 122, .38, .88)],
    )[age]

    def tuft(p, heading, high, size):
        # Side shoots share wood up to the last fork. The lower side
        # carries drooping older leaves, the upper side grows into light.
        for j in range(5):
            yaw = heading+(j-2)*.74+rng.uniform(-.24, .24)
            pitch = rng.uniform(-.56, .63)+high*.54
            twig = curve(p, yaw, size*rng.uniform(.49, .93),
                         lambda t: pitch+.48-.85*t, 4, rng, .21)
            crown.limb(twig, .005, .0017, sides=4)
            for k in range(6):
                q, _ = at(twig, .22+.78*k/5)
                side = 1 if k%2 else -1
                az = yaw+side*rng.uniform(.51, 1.34) if k<5 else yaw
                tilt = pitch*.59+rng.uniform(-.72, .27)+.08*k
                axis = direction(az, tilt)
                crown.spray(q, axis, rotate(UP, axis, rng.uniform(-.68, .68)),
                            rng.uniform(1.12, 1.55))

    for start, bearing, reach, end in limbs:
        base = along(trunk, clear+depth*start)
        az = math.radians(bearing)+rng.uniform(-.11, .11)
        radial = direction(az, 0)
        across = np.cross(UP, radial)
        run = radius*reach
        rise = depth*(end-start)
        bow = rng.uniform(-.28, .28)
        path = [base+UP*rise*(t+.12*math.sin(math.pi*t))
                +radial*run*(t+.094*math.sin(math.tau*t))
                +across*run*(bow*math.sin(math.pi*t)+.06*math.sin(t*3*math.pi))
                for t in np.linspace(0, 1, 15)]
        r = dbh*.5*(.40+.46*(end-start))*(1-start)**.76
        crown.limb(path, r, .007, sides=10)
        # Alternate secondary forks along the outside of each ascending limb.
        count = 7 if end-start > .27 else 6
        for i in range(count):
            t = .38+.62*(i+rng.uniform(.22, .88))/count
            p, _ = at(path, t)
            yaw = az+(-1 if i%2 else 1)*rng.uniform(.68, 1.53) if i+1<count else az
            pitch = rng.uniform(.18, .96)+.21*end
            length = radius*rng.uniform(.26, .44)*(1.15-.43*t)
            fork = curve(p, yaw, length, lambda u: pitch+.34-.69*u, 7, rng, .21)
            crown.limb(fork, min(r*.53, .021)*(1-.53*t), .004, sides=6)
            tuft(fork[-1], yaw, end, 1.)
    # A tight inner fork both at the top and below it fills the gaps
    # between the ascending limbs without erasing the scalloped rim.
    for i in range(8):
        p = along(trunk, trunk[-1, 2]-.70*i)
        az = 2.4*i+.82
        fork = curve(p, az, .45+.095*i, lambda u: 1.11-.88*u, 7, rng, .26)
        crown.limb(fork, .009+.001*i, .004, sides=6)
        tuft(fork[-1], az+math.pi*.65, .75, .95)
    for i in range(8):
        p = along(trunk, trunk[-1, 2]-.21*i)
        az = 2.399963*i+age
        fork = curve(p, az, .63+.12*i, lambda u: 1.21-.82*u, 8, rng, .22)
        crown.limb(fork, .011, .005, sides=7)
        tuft(fork[-1], az, 1., .91)
    return [(p, quat(axis, normal), s) for p, axis, normal, s, _ in crown.candidates]


# Main forks: insertion in the live crown, bearing in degrees, reach and
# height of the last woody fork. A continuous central stem fills the skylight
# between the ascending arms. The lower canopy spreads towards a lateral gap.
SPREADING_FORKS = {
    'dominant': (
        [(0, 29, .62, .54), (.08, 197, .55, .73), (.19, 304, .52, .69), (.32, 102, .44, .80)],
        [(0, 230, .67, .56), (.05, 62, .62, .77), (.16, 137, .56, .65), (.23, 339, .62, .72)],
        [(0, 156, .64, .73), (.04, 333, .71, .51), (.13, 242, .62, .67), (.21, 66, .54, .81)],
    ),
    'subcanopy': (
        [(0, 283, .51, .56), (.16, 52, .57, .68), (.25, 157, .52, .74)],
        [(0, 212, .46, .47), (.09, 18, .71, .66), (.19, 111, .60, .75)],
        [(0, 158, .74, .59), (.07, 318, .62, .71), (.18, 237, .53, .75)],
    ),
}


def spreading_crown(family, age, rng, body, trunk, clear, height, radius, dbh):
    """Rounded, overlapping heads on sinuous forks at different heights."""
    crown = Crown(rng, body)
    tall = family == 'dominant'
    depth = height-clear
    # Reserve the outer part of the crown radius for leafy shoots.
    radius *= .87 if tall else .94
    size = radius/(4.4 if tall else 4.35)
    forks = SPREADING_FORKS[family][age]

    def head(base, az, lift, span):
        # Each head fans out around its supporting twig. Old shoots
        # hang over the rim while the terminal shoots catch overhead light.
        for j in range(5):
            yaw = az+(j-2)*1.17+rng.uniform(-.35, .35)
            pitch = rng.uniform(-.98, .39)+lift*.68
            shoot = curve(base, yaw, span*rng.uniform(.60, 1.06),
                          lambda t: pitch+.58-.94*t, 4, rng, .21)
            crown.limb(shoot, .006, .0018, sides=4)
            for k in range(6):
                p, tangent = at(shoot, .19+.81*k/5)
                angle = (1 if k%2 else -1)*rng.uniform(.53, 1.47)
                axis = direction(yaw+angle, pitch*.68+rng.uniform(-.71, .45)+.069*k)
                if k==5:
                    axis = gt.unit(tangent+UP*.33)
                normal = rotate(UP, axis, rng.uniform(-.78, .78))
                scale = rng.uniform(1.12, 1.54) if tall else rng.uniform(.99, 1.33)
                # Keep terminal buds, leave a gap on alternate shoots.
                if k!=2 or j%2:
                    crown.spray(p, axis, normal, scale)

    def branch(origin, az, rise, length, r, high):
        # Let the outer forks level off under the crown surface. Keep
        # room above them for the shoots and their final flush of leaves.
        ceiling = height-size*1.50
        rise = min(rise, math.asin(np.clip((ceiling-origin[2])/length, -.5, 1.))-.14)
        limb = curve(origin, az, length, lambda u: rise+.49-.82*u+.23*u**4, 8, rng, .14)
        crown.limb(limb, r, .007, sides=7)
        count = 6 if tall else 5
        for i in range(count):
            t = .33+.67*(i+rng.uniform(.2, .94))/count
            p, _ = at(limb, t)
            yaw = az+(-1 if i%2 else 1)*rng.uniform(.62, 1.72) if i<count-1 else az
            pitch = rng.uniform(-.24, .74)+.22*high
            twig = curve(p, yaw, size*rng.uniform(.64, 1.21),
                         lambda u: pitch+.33-.57*u, 4, rng, .24)
            crown.limb(twig, .011, .004, sides=5)
            head(twig[-1], yaw, high, size)

    for start, bearing, reach, end in forks:
        base = along(trunk, clear+start*depth)
        az = math.radians(bearing)
        run = radius*reach
        radial, side = direction(az, 0.), direction(az+math.pi/2, 0.)
        bow = rng.uniform(-.28, .28)
        phase = rng.uniform(0., math.tau)
        path = []
        for t in np.linspace(0, 1, 19):
            f = math.sin(math.pi*t)
            offset = t+.12*f+.061*math.sin(2*math.pi*t)
            bend = f*(bow+.089*math.sin(8*t+phase))
            path.append(base+run*(offset*radial+bend*side)+UP*(end-start)*depth*t)
        r = dbh*(.25+.11*(end-start))*(1-start)
        crown.limb(path, r, .018, sides=11)
        for i in range(5):
            t = .32+.165*i+rng.uniform(-.043, .01)
            p, _ = at(path, t)
            yaw = az+(-1 if i%2 else 1)*rng.uniform(.88, 1.59) if i<4 else az
            length = radius*rng.uniform(.33, .53)*(1.14-.38*t)
            pitch = rng.uniform(-.11, .52)+.42*t if i<4 else rng.uniform(.71, 1.19)
            if tall and i==0:
                yaw = az+(-1 if start < .12 else 1)*1.91
                pitch = .13
            if tall and i==3:
                yaw += .54
            branch(p, yaw, pitch, length, r*(.61-.35*t), start+t*(end-start))

    for i in range(4):
        p = along(trunk, trunk[-1, 2]-.10*depth*i)
        az = math.radians(forks[0][1])+1.24+i*2.4
        branch(p, az, .76-.1*i, size*(1.06+.45*i), .018+.004*i, 1.-i*.1)
    return [(p, quat(axis, normal), s) for p, axis, normal, s, _ in crown.candidates]


def sapling_crown(age, rng, body, trunk, clear, height, radius, dbh):
    """A young leader with short successive flushes of lateral growth."""
    crown = Crown(rng, body)
    # A slender upright seedling, a low fork and a broader light-seeking crown.
    # Heights are relative to the leafy part of the stem.
    arms = (
        [(0, 60, .32, .13), (.105, 192, .53, .29), (.22, 318, .41, .39),
         (.31, 96, .50, .54), (.37, 230, .49, .69), (.48, 21, .47, .64),
         (.64, 159, .31, .79), (.71, 290, .22, .87)],
        [(0, 210, .70, .54), (.08, 58, .58, .19), (.17, 325, .63, .42),
         (.28, 135, .51, .55), (.34, 22, .50, .58), (.41, 254, .32, .66),
         (.55, 82, .44, .71), (.62, 190, .38, .77), (.70, 350, .28, .87)],
        [(0, 330, .49, .19), (.08, 150, .65, .29), (.19, 19, .71, .49),
         (.23, 247, .58, .46), (.31, 99, .56, .60), (.42, 200, .62, .68),
         (.46, 322, .50, .73), (.56, 60, .45, .81), (.67, 156, .36, .83)],
    )[age]

    def flush(path, az, pitch, size):
        for side, t in [(-1, .29), (1, .61), (0, 1.)]:
            p, _ = at(path, t)
            yaw = az+side*rng.uniform(.68, 1.24)
            axis = direction(yaw, pitch+.61*t+rng.uniform(-.37, .32))
            crown.spray(p, axis, rotate(UP, axis, rng.uniform(-.55, .55)),
                        size*rng.uniform(.87, 1.13))

    for start, degrees, reach, end in arms:
        base = along(trunk, clear+(height-clear)*start)
        az = math.radians(degrees)+rng.uniform(-.19, .19)
        radial = direction(az, 0.)
        run, rise = radius*reach, (end-start)*(height-clear)
        bow = np.cross(UP, radial)*rng.uniform(-.09, .09)
        path = [base+radial*run*t**1.35+UP*rise*(1.5*t-.5*t*t)+bow*math.sin(math.pi*t)
                for t in np.linspace(0, 1, 14)]
        r = dbh*(.35+.34*(end-start))*(1-.75*start)
        crown.limb(path, r, .0011, sides=12)
        count = 6 if reach > .45 else 5
        for i in range(count):
            t = .21+.79*(i+rng.uniform(.22, .92))/count
            p, _ = at(path, t)
            side = 1 if i%2 else -1
            yaw = az+side*rng.uniform(.65, 1.40) if i+1 < count else az
            pitch = rng.uniform(-.39, .80)+.42*end
            shoot = curve(p, yaw, rng.uniform(.13, .31)*(1.15-.42*t),
                          lambda u: pitch+.27-.58*u, 7, rng, .18)
            crown.limb(shoot, min(.003, r*.65), .0008, sides=9)
            flush(shoot, yaw, pitch*.68-.56, .72)
    for i in range(3):
        az = 2.4*i+age
        base = along(trunk, trunk[-1, 2]-.068*i)
        shoot = curve(base, az, .17, lambda u: 1.24-.55*u, 6, rng, .16)
        crown.limb(shoot, .002, .0008, sides=7)
        flush(shoot, az, .18, .59)
    return [(p, quat(axis, normal), s) for p, axis, normal, s, _ in crown.candidates]


def tree_fern(variant, rng, body, growth, stem, dbh):
    """Spiral leaf bases and an ageing rosette of arching fronds."""
    height = stem[-1, 2]
    count = int(height*42)
    for i in range(count):
        t = (i+.5)/count
        p = along(stem, .06+(height-.16)*t)
        radial = direction(i*2.399963+rng.uniform(-.11, .11), 0)
        # Tapered leaf bases overlap like scales. Younger stipes remain
        # longer at the neck, where old fronds have recently broken off.
        reach = dbh*(.56+.25*t**8)*rng.uniform(.96, 1.09)
        path = [p+radial*dbh*.37-UP*.055, p+radial*dbh*.48,
                p+radial*reach+UP*(.052+.12*t**12)]
        body.tube(path, [.034, .044, .015+.016*t], 8)

    top = stem[-1]
    for i in range(5):
        outward = direction(i*2.4, 0)
        h = rng.uniform(.35, .86)
        base = top+outward*.047
        curl = [base+UP*h*t+outward*(.08*t*t) for t in np.linspace(0, 1, 9)]
        # A tightening spiral continues the stem tangent at the crozier.
        p = curl[-1]
        for theta in np.linspace(0., math.tau*1.38, 26)[1:]:
            r = .085*math.exp(-.20*theta)
            curl.append(p+outward*(.085-r*math.cos(theta))+UP*r*math.sin(theta))
        growth.tube(curl, np.linspace(.015, .004, len(curl)), 6)

    for i in range(31):
        age = i/30
        az = i*2.399963+rng.uniform(-.12, .12)
        radial = direction(az, 0)
        # The old outer skirt droops, new leaves rise above the centre.
        pitch = 49-78*age+9*math.sin(az+variant)+rng.uniform(-7, 7)
        if variant == 2:
            pitch -= 20*age**3
        spread = (.52+.60*math.sin(math.pi*age)**.67)*rng.uniform(.88, 1.21)
        origin = top+radial*(.025+.118*age)+UP*(.12-.30*age)
        body.tube([top-UP*.16, origin], [.024, .015], 6)
        yield origin, gt.frond_rotation(math.degrees(az)-90, pitch), (
            spread*rng.uniform(.68, .94), spread*1.10, spread*(.72 if variant == 1 else 1.)*min(1., .43+1.5*age))


def bole(crown, path, dbh, top_radius=.02, power=.8, buttress=False, clear=0.):
    H = path[-1, 2]
    radii = []
    for p in path:
        t = p[2]/H
        flare = 1.+.55*max(0., 1-p[2]/(1.2 if dbh < 1.5 else 3.))**2
        r = dbh*.5*flare*max(top_radius/(dbh*.5), (1-t)**power)
        radii.append(r)
    crown.body.tube(path, radii, 20 if dbh > 2 else 14, repeat_m=2., buttress=buttress)


def dead_stubs(crown, path, z0, z1, count, length, droop=-.5):
    rng = crown.rng
    for k in range(count):
        z = rng.uniform(z0, z1)
        a = k*2.39996+rng.uniform(-.4, .4)
        p = along(path, z)
        pts = curve(p, a, length*rng.uniform(.35, 1.), lambda u: droop*(.4+.6*u), steps=3)
        crown.limb(pts, .03, .006, sides=4)


def whorls(crown, path, *, z0, z1, tiers, arms, length, elevation, radius, shoot, rng_twist=.35, skip=0.):
    """Regular tiers of primaries; length(t) and elevation(t, u) shape the crown."""
    rng = crown.rng
    for tier in range(tiers):
        t = tier/(tiers-1)
        z = z0+(z1-z0)*t+rng.uniform(-.15, .15)*(z1-z0)/tiers
        n = arms(t) if callable(arms) else arms
        for arm in range(n):
            if rng.random() < skip:
                continue
            a = arm*math.tau/n+tier*2.39996+rng.uniform(-rng_twist, rng_twist)
            L = length(t)*rng.uniform(.8, 1.15)
            if L < .2:
                continue
            p = along(path, z)
            prim = curve(p, a, L, lambda u, t=t: elevation(t, u), steps=7, rng=rng, wobble=.06)
            crown.limb(prim, radius(t), .008, sides=6)
            shoot(prim, L, t)


def flat(axis, side):
    return gt.unit(UP-axis*np.dot(UP, axis))


def outward(axis, side):
    # Hanging sprays face sideways (away from the limb), not up.
    h = gt.unit(np.cross(UP, axis)) if abs(axis[2]) < .97 else np.array([1., 0, 0])
    return gt.unit(h*side+UP*.25)


# --------------------------------------------------------------------------
def hemlock(crown, H, R, dbh):
    """Mature spreading crown, with smaller leaders emerging through the canopy."""
    rng = crown.rng
    path = trunk_path(H, rng, lean=(.048, -.021), sinuous=.018, steps=41)
    bole(crown, path, dbh, top_radius=.014, power=.73, buttress=True)
    dead_stubs(crown, path, H*.18, H*.39, 11, 1.05, droop=-.39)

    def bough(origin, az, reach, pitch, size):
        # Old limbs sweep low near the trunk, then lift back into the light.
        lift = rng.uniform(.52, .94)
        arm = curve(origin, az, reach, lambda t: pitch+.24*(1-t)**4+lift*t*t,
                    steps=10, rng=rng, wobble=.16)
        crown.limb(arm, .019+.012*reach, .005, sides=7)
        across = direction(az+math.pi/2, 0)
        sites = 3+round(2.6*reach)
        for k in range(sites):
            t = .13+.82*(k+rng.uniform(.1, .9))/sites
            p, axis = at(arm, t)
            side = 1 if k%2 else -1
            offset = side*across
            fan = gt.unit(axis+offset*rng.uniform(.93, 2.3))
            span = reach*(.40-.28*t)*rng.uniform(.71, 1.18)
            rise = rng.uniform(-.18, .40)
            branch = [p+span*(fan*u+UP*u*(rise+.31-.61*u))
                      for u in (0., .36, .71, 1.)]
            crown.limb(branch, .012+.006*span, .003, sides=4)
            # The upper leaf fans catch light, the outermost ones hang over
            # the edge. Anchor all of them to the bent secondary branch.
            for j, q in enumerate(branch[1:]):
                tangent = gt.unit(q-branch[j])
                if j == 0 and span < .55:
                    continue
                bearing = tangent+offset*(.25 if j == 0 else -.44 if j == 1 else .05)
                bearing += UP*(.40-.19*j+rng.uniform(-.22, .18))
                crown.spray(q, bearing, UP+offset*rng.uniform(-.58, .79),
                            size*rng.uniform(.78, 1.15))
            if k%2 == 0:
                crown.spray(p, axis+offset*.25+UP*.38, UP, size*.94)
        for j in range(3):
            p, axis = at(arm, 1-.074*j)
            crown.spray(p, axis+across*(0., .73, -.73)[j]-UP*.42, UP, size*.9)

    # Stagger insertions around the bole. Break up the silhouette with a
    # few long, isolated lower limbs and a fuller, off-centre upper crown.
    for i in range(45):
        t = i/44
        z = H*(.37+.615*t)+rng.uniform(-.19, .19)
        az = i*2.39996+rng.uniform(-.41, .41)
        envelope = (.59+.20*math.sin(math.pi*t)-.49*t**4)
        reach = R*envelope*rng.uniform(.63, 1.13)*(1+.10*math.cos(az-.45))
        bough(along(path, z), az, reach, -.50+.46*t+rng.uniform(-.19, .17),
              1.84-.51*t**4)

    for angle, base, top, extent in [(2.7, .54, .92, .41), (-.52, .60, .96, .36),
                                     (1.1, .66, .89, .42)]:
        origin = along(path, H*base)
        radial = direction(angle, 0)
        fork = np.array([origin+UP*H*(top-base)*t+radial*R*extent*(1-(1-t)**2)
                         for t in np.linspace(0, 1, 11)])
        crown.limb(fork, dbh*.16, .009, sides=9)
        for i in range(8):
            t = .35+.65*i/7
            az = angle+(-1)**i*rng.uniform(.23, 1.68)
            bough(at(fork, t)[0], az, R*(.54-.32*t)*rng.uniform(.7, 1.1),
                  rng.uniform(-.26, .17), 1.61)
    for j in range(10):
        crown.spray(along(path, H-.13*j), direction(j*2.4, .73-.075*j), UP, 1.19)
    return H


def spruce(crown, H, R, dbh):
    """A tapered leader above overlapping, swept boughs with hanging skirts."""
    rng = crown.rng
    # Deep skirt, tall sheltered spire, exposed slope with a long leeward side.
    height, width, clear, lean, wind, tiers, drop = (
        (1., 1., .19, (.006, -.008), .05, 28, 1.48),
        (1.10, .76, .25, (-.012, .008), .09, 32, 1.17),
        (.81, 1.08, .23, (.069, .037), .42, 25, 1.35),
    )[(crown.variant-1)%3]
    H *= height
    path = trunk_path(H, rng, lean=lean, sinuous=.007, steps=43)
    bole(crown, path, dbh, top_radius=.012, power=.95)
    dead_stubs(crown, path, 1.4, H*clear+.5, 18, 1.1, droop=-.54)

    for tier in range(tiers):
        t = tier/(tiers-1)
        z = H*(clear+(.975-clear)*t)+rng.uniform(-.18, .18)
        arms = rng.choice((4, 5, 6)) if t < .78 else rng.choice((4, 5))
        phase = tier*2.39996+rng.uniform(-.52, .52)
        reach = R*width*(1-t)**.86*(.91+.12*math.sin(math.pi*t)+.095*math.sin(1.8*tier))
        for arm in range(arms):
            az = phase+math.tau*arm/arms+rng.uniform(-.23, .23)
            origin = along(path, z+rng.uniform(-.24, .24))
            length = (.19+reach*rng.uniform(.69, 1.16))*(1+wind*math.cos(az-.49))
            # Older boughs sag in the middle and sweep back up at the tips.
            pitch = -.51+.85*t**1.8+rng.uniform(-.20, .18)
            lift = rng.uniform(.65, 1.03)
            limb = curve(origin, az, length, lambda u: pitch+.29*(1-u)**4+lift*u**3,
                         steps=9, rng=rng, wobble=.085)
            crown.limb(limb, .011+.052*(1-t), .004, sides=6)
            across = direction(az+math.pi/2, 0)
            scale = (1.97-.92*t**3)*rng.uniform(.89, 1.11)
            sites = 3+round(2.53*length)
            for k in range(sites):
                u = .09+.84*(k+rng.uniform(.15, .85))/sites
                p, axis = at(limb, u)
                side = 1 if k%2 else -1
                radial = gt.unit(axis+across*side*rng.uniform(.84, 1.65))
                span = length*(.34-.21*u)*rng.uniform(.70, 1.15)
                sag = drop*(1-.79*t*t)*rng.uniform(.71, 1.28)
                mid = p+radial*(span*.53)-UP*(span*.09*sag)
                tip = p+radial*span-UP*(span*.52*sag)
                crown.limb([p, mid, tip], .009, .003, sides=4)
                down = gt.unit(radial-UP*sag)
                crown.spray(tip, down, rotate(UP, down, side*rng.uniform(.44, 1.32)),
                            scale*rng.uniform(.78, 1.17))
                if span > .31 and k%3 != 1:
                    curtain = gt.unit(axis*.54+across*side*.27-UP*sag*1.4)
                    crown.spray(mid, curtain, across, scale*.94)
                if k%4 == 0:
                    crown.spray(p, axis+across*side*.29+UP*.15, UP, scale*.84)
            tip, axis = at(limb, 1.)
            crown.spray(tip, axis, UP, scale*.83)
            for side in (-1, 1):
                p, axis = at(limb, .84)
                fan = gt.unit(axis+across*side*.90-UP*.27)
                crown.spray(p, fan, UP+side*.55*across, scale*.84)

    for i in range(14):
        tip = direction(i*2.39996, 1.48-.078*i)
        crown.spray(along(path, H-.105*i), tip, UP, .78+.038*i)
    return H


def fir(crown, H, R, dbh):
    """Stiff fans on swept boughs, with a shorter windward side on the ridge."""
    rng = crown.rng
    # Full older cone, narrow spire, wind-pruned crown.
    height, width, clear, lean, wind, tiers, taper = (
        (.85, .83, .115, (-.009, .011), .04, 26, .76),
        (1., .69, .19, (.008, -.011), .08, 29, .90),
        (.73, .90, .135, (.066, .035), .45, 24, .76),
    )[(crown.variant-1)%3]
    H *= height
    path = trunk_path(H, rng, lean=lean, sinuous=.006, steps=39)
    bole(crown, path, dbh, top_radius=.011, power=.91)
    dead_stubs(crown, path, .85, H*clear+.6, 13, .79, droop=-.51)

    # Stagger nodes within each year's growth. The outer tips of old,
    # weight-bearing limbs turn up, and the new shoots follow that lift.
    for tier in range(tiers):
        t = tier/(tiers-1)
        z = H*(clear+(.975-clear)*t)+rng.uniform(-.14, .14)
        arms = rng.choice((5, 6, 7)) if t < .74 else rng.choice((4, 5))
        phase = tier*2.4+rng.uniform(-.6, .6)
        span = R*width*(1-t)**taper
        span *= .84+.22*math.sin(t*math.pi*1.23)
        for arm in range(arms):
            az = phase+math.tau*arm/arms+rng.uniform(-.24, .24)
            p = along(path, z+rng.uniform(-.25, .25))
            length = (.17+span*rng.uniform(.77, 1.19))*(1+wind*math.cos(az-.53))
            pitch = -.37+.71*t**1.7+rng.uniform(-.20, .19)
            lift = rng.uniform(.43, .87)
            limb = curve(p, az, length, lambda u: pitch+lift*u*u, 9, rng, .088)
            crown.limb(limb, .012+dbh*.069*(1-t), .004, sides=7)
            scale = (1.65-.54*t**3)*rng.uniform(.92, 1.15)
            across = direction(az+math.pi/2, 0.)
            count = 3+round(length*2.55)
            for i in range(count):
                u = .08+.85*(i+rng.uniform(.18, .78))/count
                base, axis = at(limb, u)
                side = 1 if i%2 else -1
                fork = gt.unit(axis+across*side*rng.uniform(.96, 1.93))
                reach = length*(.33-.22*u)*rng.uniform(.68, 1.07)
                tip = base+fork*reach+UP*reach*rng.uniform(-.18, .21)
                mid = (base+tip)*.5-UP*reach*.089
                crown.limb([base, mid, tip], .009, .0028, sides=4)
                out = gt.unit(tip-mid+axis*.12)
                crown.spray(tip, out, rotate(UP, out, side*rng.uniform(-.77, .42)), scale)
                if reach > .19:
                    lower = gt.unit(axis+side*.35*across-UP*rng.uniform(.13, .67))
                    crown.spray(mid, lower, rotate(UP, lower, -side*.63), scale*.96)
                if i%3 == 0:
                    crown.spray(base, axis+UP*.28, UP+side*.48*across, scale*.85)
            tip, axis = at(limb, 1.)
            crown.spray(tip, axis, UP, scale*.90)
            for side in (-1, 1):
                point, axis = at(limb, .84)
                crown.spray(point, axis+across*.82*side, UP+side*.54*across, scale*.88)

    for i in range(13):
        axis = direction(i*2.40, 1.45-.077*i)
        crown.spray(along(path, H-.085*i), axis, UP, .85+.032*i)
    return H


def red_cypress_bole(body, path, dbh):
    # Closely spaced rings carry the flutes into the roots. Keep the bark
    # seam fixed up the trunk so vertical grain doesn't spiral as it tapers.
    sides = 32
    z = path[:, 2, None]
    theta = np.linspace(0, math.tau, sides+1)
    phase = theta + .14*np.sin(z*.38+theta)
    ribs = (.5+.5*np.cos(5*phase+.65*np.sin(3*theta)))**2
    radius = dbh*.5*((path[-1, 2]-z)/(path[-1, 2]-1.3))**.77
    radius = np.maximum(radius, .25)*(1+.028*np.sin(7*phase)+.037*np.cos(3*phase))
    radius += dbh*(.14+.44*ribs*(1+.28*np.sin(2*theta+.4)))*np.maximum(1-z/1.3, 0)**2
    radius += .25*(ribs-.42)*np.exp(-z/5)
    start = len(body.points)
    rings = np.empty((len(path), sides+1, 3))
    rings[:, :, :2] = path[:, None, :2]+radius[:, :, None]*np.stack([np.cos(theta), np.sin(theta)], axis=1)
    rings[:, :, 2] = z
    surface = rings[:, :-1]
    across = np.roll(surface, -1, axis=1)-np.roll(surface, 1, axis=1)
    normals = np.cross(across, np.gradient(surface, path[:, 2], axis=0))
    normals /= np.linalg.norm(normals, axis=2, keepdims=True)
    normals = np.concatenate([normals, normals[:, :1]], axis=1)
    body.points.extend(map(tuple, rings.reshape(-1, 3)))
    body.normals.extend(map(tuple, normals.reshape(-1, 3)))
    body.uvs.extend((j*7/sides, h/2.8) for h in path[:, 2] for j in range(sides+1))
    for i in range(len(path)-1):
        for j in range(sides):
            a = start+i*(sides+1)+j
            b = a+sides+1
            body.indices.extend([a, a+1, b+1, a, b+1, b])
    # A fan from the centre stays inside the concave root outline.
    for i in (0, len(path)-1):
        centre = len(body.points)
        body.points.append(tuple(path[i]))
        body.normals.append((0, 0, 1 if i else -1))
        body.uvs.append((.5, path[i, 2]/2.8))
        for j in range(sides):
            a = start+i*(sides+1)+j
            body.indices.extend([centre, a, a+1] if i else [centre, a+1, a])


def red_cypress(crown, H, R, dbh):
    rng = crown.rng
    path = trunk_path(H*.90, rng, lean=(.014, .022), sinuous=.019)
    path = np.vstack(([0, 0, 0], [0, 0, .50], [0, 0, 1.3], path[2:]))
    red_cypress_bole(crown.body, path, dbh)
    # The old central stem ends in a short fork above the living leaders.
    snag = path[-1]+np.array([[0, 0, 0], [.21, .12, 1.1], [.13, .19, 2.2],
                              [.49, .27, 3.37], [.48, .36, H*.10]])
    crown.limb(snag, .24, .063, sides=9)
    crown.limb(curve(snag[1], 3.1, 1.6, lambda t: .65+.45*t, steps=3), .095, .02)
    for k in range(6):
        p = along(path, H*(.30+.026*k))
        stub = curve(p, k*2.4, rng.uniform(1.45, 2.65), lambda t: .4-.51*t, steps=3, rng=rng, wobble=.22)
        crown.limb(stub, rng.uniform(.12, .24), .048, sides=7)

    def bough(origin, az, length, pitch):
        # Sweeping boughs carry banks of paired fans. Every fan starts on
        # wood, including those at the outer tips of the crown.
        sag = rng.uniform(.54, 1.06)
        branch = curve(origin, az, length, lambda t: pitch-sag*t, steps=5, rng=rng, wobble=.18)
        crown.limb(branch, .036+.025*length, .013, sides=6)
        vigor = rng.uniform(.88, 1.20)
        count = round(length*1.65)
        for i in range(count):
            t = .21+.75*(i+rng.random())/count
            p, d = at(branch, t)
            side = 1 if i%2 else -1
            a = math.atan2(d[1], d[0])+side*rng.uniform(.57, 1.36)
            reach = .42+length*(1-t)*rng.uniform(.43, .84)
            rise = rng.uniform(.04, .56)+d[2]*.48
            curl = rng.uniform(.48, .94)
            fork = curve(p, a, reach, lambda u: rise-curl*u, steps=3)
            crown.limb(fork, .018+.012*reach, .005, sides=4)
            bank = rng.uniform(-.65, .65)
            fans = round(3+reach*2.8)
            for j in range(fans):
                u = (j+rng.uniform(.4, 1))/fans
                q, tangent = at(fork, u)
                yaw = a+(-1 if j%2 else 1)*rng.uniform(.36, 1.04)*(1-.55*u)
                axis = direction(yaw, math.asin(tangent[2])+rng.uniform(-.21, .24))
                normal = rotate(flat(axis, side), axis, bank+rng.uniform(-.32, .32))
                crown.spray(q, axis, normal, vigor*rng.uniform(.94, 1.56))
        tip, axis = at(branch, 1.)
        crown.spray(tip, axis, flat(axis, 1), vigor)

    # Limbs turn up into independent crowns at different heights. The
    # lowest, older ones spread wide, leaving gaps below the denser top.
    for k in range(10):
        t = k/9
        a = k*2.39996+rng.uniform(-.38, .38)
        p = along(path, H*(.428+.36*t+rng.uniform(-.018, .018)))
        reach = R*rng.uniform(.39, .74)*(1-.42*t)
        lift = H*rng.uniform(.102, .171)
        leader = np.array([p+direction(a+.14*math.sin(5*u), 0)*reach*(1-(1-u)**2.2)
                           +UP*lift*u for u in np.linspace(0, 1, 8)])
        crown.limb(leader, dbh*(.14-.056*t), .062, sides=9)
        for j in range(5):
            u = .32+.17*j
            q, _ = at(leader, u)
            angle = a
            if j < 4:
                angle += (-1 if j%2 else 1)*rng.uniform(.62, 1.55)
            bough(q, angle, rng.uniform(2.35, 4.75)*(1-.18*t), rng.uniform(.27, .75)+.36*u)
    for k in range(9):
        p = along(path, H*(.77+.016*k))
        bough(p, k*2.4, rng.uniform(2.55, 4.05), rng.uniform(.85, 1.33))
    return H


def hinoki(crown, H, R, dbh):
    rng = crown.rng
    path = trunk_path(H, rng, sinuous=.003)
    bole(crown, path, dbh, top_radius=.04, power=1.05, buttress=True)
    dead_stubs(crown, path, H*.3, H*.48, 16, 2.2, droop=-.15)

    def bough(origin, azimuth, reach, lift):
        # The live fans occupy the outer fork of each bough. Older wood
        # between the trunk and the first fork stays visible from below.
        sag = rng.uniform(26, 52)
        primary = curve(origin, azimuth, reach, lambda u: math.radians(lift-sag*u),
                        steps=7, rng=rng, wobble=.14)
        crown.limb(primary, .025+.023*reach, .012, sides=7)
        vigor = rng.uniform(.65, 1.12)
        first = rng.uniform(.20, .51)
        count = max(4, int(reach*rng.uniform(1.35, 1.85)))
        for i in range(count):
            t = first+(1-first)*(i+rng.uniform(.1, .9))/count
            p, axis = at(primary, t)
            side = 1 if i % 2 else -1
            spread = side*rng.uniform(.48, 1.18)
            angle = math.atan2(axis[1], axis[0])+spread
            length = .35+reach*(1-t)*rng.uniform(.50, .85)
            pitch = rng.uniform(6, 28)
            droop = rng.uniform(28, 58)
            fork = curve(p, angle, length, lambda u: math.radians(pitch-droop*u), steps=4)
            crown.limb(fork, .014+.012*length, .006, sides=4)
            # Neighbouring sprays share the bank of their fork; tips hang
            # further over as it sags. Each pair opens away from the wood.
            bank = rng.uniform(-.50, .50)
            fans = max(3, round(length*vigor*rng.uniform(2.8, 4.4)))
            for j in range(fans):
                u = (j+rng.uniform(.25, .85))/fans
                q, tangent = at(fork, u)
                yaw = angle+(-1 if j % 2 else 1)*rng.uniform(.3, .95)*(1-.6*u)
                axis = direction(yaw, math.asin(tangent[2])+rng.uniform(-.25, .14))
                crown.spray(q, axis, rotate(flat(axis, side), axis, bank),
                            (.67+.36*vigor)*rng.uniform(.70, 1.24))
        tip, axis = at(primary, 1.)
        crown.spray(tip, axis, flat(axis, 1), .95)

    # A few dominant limbs share the bright side of the tree. On the
    # sheltered side they stop short, leaving windows into the crown.
    light = rng.uniform(0, math.tau)

    def grow_boughs(axis, count, z0, z1, radius):
        for i in range(count):
            t = (i+rng.random())/count
            z = z0+(z1-z0)*t
            a = i*2.39996+rng.uniform(-.85, .85)+light
            envelope = (.62+.50*math.sin(math.pi*t))*(1-t)**.43
            reach = .35+radius*envelope*(1+.19*math.cos(a-light))*rng.uniform(.68, 1.2)
            bough(along(axis, z), a, reach, rng.uniform(12, 39)+14*t)
        q, tangent = at(axis, 1.)
        crown.spray(q, tangent, [1, 0, 0], .8)

    grow_boughs(path, 37, H*.445, H*.997, R)
    # Secondary leaders fork out of the bole and turn upwards, each
    # carrying a smaller crown at a different height and azimuth.
    for offset, start, top, width in [(.65, .63, .95, .45), (3.2, .55, .85, .52)]:
        origin = along(path, H*start)
        radial = direction(light+offset, 0)
        leader = np.array([origin+radial*R*width*(1-(1-u)**2.6)+UP*H*(top-start)*u
                           for u in np.linspace(0, 1, 9)])
        crown.limb(leader, dbh*.085, .035, sides=9)
        grow_boughs(leader, 13, origin[2]+(top-start)*H*.32, top*H, R*width)
    return H


def taiwania(crown, H, R, dbh):
    rng = crown.rng
    path = trunk_path(H, rng, sinuous=.0015)
    bole(crown, path, dbh, top_radius=.06, power=.85, buttress=dbh > 1.6)
    dead_stubs(crown, path, H*.35, H*.55, 12, 2., droop=-.2)

    def shoot(prim, L, t):
        # Long whip-like branchlets hang straight down from arched limbs.
        crown.shoots(prim, L, t0=.15, count=int(8+L*4), frac=.55, spread=.9, sag=-1.4,
                     normal=outward, spacing=.3, scale=1.1, radius=.01, dangle=-.9, tilt=.25)
    # Emergent dome: ascending limbs high on a column of clear trunk.
    whorls(crown, path, z0=H*.55, z1=H*.985, tiers=14, arms=6,
           length=lambda t: R*(.62+.38*math.sin((1-t)*math.pi*.62))*(1-t*.45)+.3,
           elevation=lambda t, u: math.radians(42+15*t-52*u),
           radius=lambda t: max(.04, dbh*.08*(1-t*.8)), shoot=shoot)
    return H


def pine_two(crown, H, R, dbh):
    rng = crown.rng
    path = trunk_path(H*.9, rng, lean=(.05, -.03), sinuous=.02)
    bole(crown, path, dbh, top_radius=.06, power=.7)
    dead_stubs(crown, path, H*.25, H*.5, 10, 1.8, droop=-.15)

    def tufts(prim, L):
        # Brush-like needle tufts crowd the outer, upturned shoot ends.
        for j in range(int(7+L*3)):
            q, d = at(prim, rng.uniform(.55, 1.))
            fa = math.atan2(d[1], d[0])+rng.uniform(-1.0, 1.0)
            sub = curve(q, fa, rng.uniform(.6, 1.4), lambda u: math.radians(10+45*u), steps=3)
            crown.limb(sub, .025, .01, sides=4)
            for k in range(4):
                p, e = at(sub, .3+.23*k)
                ax = gt.unit(e+UP*.6+np.array([rng.uniform(-.5, .5) for _ in range(3)]))
                crown.spray(p, ax, outward(ax, 1 if k % 2 else -1), rng.uniform(1.0, 1.25))
    # Irregular, wind-shaped, flat-topped crown from a few big ascending limbs.
    for k in range(22):
        a = k*2.39996+rng.uniform(-.5, .5)
        z = H*rng.uniform(.48, .86)
        p = along(path, min(z, path[-1, 2]))
        L = R*rng.uniform(.55, 1.05)*(1.05-.5*(z/H-.5))
        prim = curve(p, a, L, lambda u: math.radians(40-38*u), steps=7, rng=rng, wobble=.3)
        crown.limb(prim, dbh*rng.uniform(.08, .13), .02, sides=8)
        tufts(prim, L)
    tufts(path[path[:, 2] > H*.7], 3.)
    return H


def pine_five(crown, H, R, dbh):
    rng = crown.rng
    path = trunk_path(H, rng, lean=(-.015, .02), sinuous=.008)
    bole(crown, path, dbh, top_radius=.04, power=.8)
    dead_stubs(crown, path, H*.2, H*.36, 12, 1.5, droop=-.3)

    def shoot(prim, L, t):
        # Whorled tiers; soft, long needles droop from upturned shoot tips.
        for j in range(int(6+L*3.2)):
            q, d = at(prim, rng.uniform(.35, 1.))
            fa = math.atan2(d[1], d[0])+rng.choice([-1, 1])*rng.uniform(.4, 1.1)
            sub = curve(q, fa, rng.uniform(.5, 1.2), lambda u: math.radians(-5+35*u), steps=3)
            crown.limb(sub, .02, .008, sides=4)
            for k in range(3):
                p, e = at(sub, .4+.3*k)
                ax = gt.unit(e+np.array([rng.uniform(-.4, .4), rng.uniform(-.4, .4), rng.uniform(-.2, .4)]))
                crown.spray(p, ax, outward(ax, 1 if k else -1), rng.uniform(1.0, 1.2))
    whorls(crown, path, z0=H*.34, z1=H*.97, tiers=14, arms=lambda t: 5 if t < .6 else 4,
           length=lambda t: R*((1-t)**.8*(1+.25*math.sin(t*math.pi)))+.4,
           elevation=lambda t, u: math.radians(8+18*t-14*u+22*u**4),
           radius=lambda t: max(.03, dbh*.08*(1-t)), shoot=shoot, skip=.25)
    return H


SPECIES = {'hemlock': hemlock, 'spruce': spruce, 'fir': fir, 'red_cypress': red_cypress,
           'hinoki': hinoki, 'taiwania': taiwania, 'pine_two': pine_two, 'pine_five': pine_five}


def build(family, rng, body, H, R, dbh, proto_faces, budget=1_300_000, *, variant=1):
    """Author the scaffold; return the height and (point, quat, scale) sprays."""
    crown = Crown(rng, body, variant=variant)
    H = SPECIES[family](crown, H, R, dbh)
    room = max(0, budget-len(body.indices)//3)//proto_faces
    picks = crown.candidates
    if len(picks) > room:
        # Uniform thinning keeps the envelope; deterministic through rng.
        picks = rng.sample(picks, room)
    return H, [(p, quat(a, n), s) for p, a, n, s, _ in picks], len(crown.candidates)


# --------------------------------------------------------------------------
# Areca palm (檳榔): one slender ringed trunk, green crownshaft, pinnate fronds.
def areca_frond(cf, length, leaflets, droop, atlas='areca_leaf', cell=0):
    """Pinnate frond along +Y: arching rachis, crowded V-held leaflets."""
    g = gt.Geometry()
    uv = cf.opaque_uv(atlas, cell)

    def rachis(t):
        # Rises from the crownshaft, then arches over; `droop` deepens the arc.
        return np.array([0., length*t, length*(.16*math.sin(t*math.pi*.75)-droop*t*t)])
    pts = [rachis(t) for t in np.linspace(0, 1, 9)]
    cf.stem(g, pts, .018, uv, sides=5)
    for j in range(leaflets):
        t = .16+.82*j/(leaflets-1)
        origin = rachis(t)
        tangent = gt.unit(rachis(min(1, t+.02))-rachis(max(0, t-.02)))
        L = .62*math.sin(math.pi*(.12+.80*t))*(1-.25*t)+.08
        for side in [-1, 1]:
            box, _ = cf.unit_bounds(atlas, cell)
            leaf = cf.single(cell, L, aspect=(box[2]-box[0])/(box[3]-box[1]), bend=.20+.15*droop, atlas=atlas)
            # Forward sweep along the rachis, V-shaped keel, tips hanging.
            sweep = math.radians(58-18*t)
            keel = math.radians(9+6*droop*t)
            local = gt.unit(np.array([side*math.sin(sweep), math.cos(sweep), 0.]))
            local = gt.unit(local+np.array([0, 0, math.sin(keel)])-np.array([0, 0, .25*droop*t]))
            yaxis = local
            right = gt.unit(np.cross(yaxis, [0, 0, 1])) if abs(yaxis[2]) < .99 else np.array([1., 0, 0])
            normal = np.cross(right, yaxis)
            rot = np.column_stack([right, yaxis, normal])
            # Follow the rachis pitch so leaflets stay attached along the arc.
            pitch = math.atan2(tangent[2], tangent[1])
            rx = np.array([[1, 0, 0], [0, math.cos(pitch), -math.sin(pitch)], [0, math.sin(pitch), math.cos(pitch)]])
            leaf.points = [tuple(rx@rot@np.array(p)) for p in leaf.points]
            leaf.normals = [tuple(rx@rot@np.array(n)) for n in leaf.normals]
            cf.append(g, leaf, origin)
    return g


def areca(variant, rng, body, crownshaft_body):
    """Return the frond placements [(point, quat, scale, prototype index)]."""
    mature = variant == 1
    H = 10.5 if mature else 5.2
    lean = (.035, .01) if mature else (-.06, .045)
    path = trunk_path(H, rng, lean=lean, sinuous=.006 if mature else .012, steps=30)
    radii = [(.085 if mature else .075)*(1+.6*max(0, 1-p[2]/.5)**2)*(1-.18*p[2]/H) for p in path]
    body.tube(path, radii, 12, repeat_m=.35)
    top = path[-1]
    tangent = gt.unit(path[-1]-path[-3])
    shaft = 1.15 if mature else .75
    s = np.array([top+tangent*shaft*u for u in np.linspace(0, 1, 6)])
    crownshaft_body.tube(s, [radii[-1]*1.12, radii[-1]*1.2, radii[-1]*1.16, radii[-1]*1.0, radii[-1]*.7, radii[-1]*.3], 12)
    crown = top+tangent*shaft*.92
    fronds = []
    count = 9 if mature else 7
    for i in range(count):
        a = i*2.39996+rng.uniform(-.2, .2)
        if i == 0:
            el, proto, sc = 82, 0, .7          # spear leaf
        elif mature and i >= count-2:
            el, proto, sc = rng.uniform(-12, 2), 1, 1.0   # oldest, hanging
        else:
            el = (62-48*i/count) if mature else (56-46*i/count)
            proto, sc = 0, rng.uniform(.92, 1.08)*(1. if mature else .78)
        axis = direction(a, math.radians(el))
        fronds.append((crown, quat(axis, flat(axis, 1) if el < 80 else [1, 0, 0]), sc, proto))
    # Infructescence clusters below the crownshaft (mature only).
    if mature:
        for k in range(2):
            a = k*2.8+.5
            base = top-tangent*.05
            stalk = curve(base, a, .5, lambda u: math.radians(-20-40*u), steps=4)
            body.tube(stalk, [.02, .018, .014, .01, .006], 5)
            for j in range(10):
                q, d = at(stalk, .3+.07*j)
                end = q+direction(a+rng.uniform(-1.4, 1.4), math.radians(rng.uniform(-80, -30)))*rng.uniform(.15, .3)
                body.tube([q, end], [.006, .004], 4)
    return H, fronds
