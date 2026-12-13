#!/usr/bin/env python3
"""Species architecture for the Taiwan montane conifers and the areca palm (T41).

Each species is a whorl/limb model with its own crown envelope, branch angle,
gravity sag, lateral shoots and spray orientation:

  hemlock      layered, flat-topped umbrella; horizontal foliage plates
  spruce       tall narrow spire; sweeping limbs with hanging branchlet curtains
  fir          dense, short, stiff whorls; blunt subalpine cone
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
    rng = crown.rng
    path = trunk_path(H, rng, lean=(.03, -.015), sinuous=.006)
    top = H*.93
    bole(crown, path[path[:, 2] <= top+1e-6], dbh, top_radius=.05, power=.65)
    dead_stubs(crown, path, H*.25, H*.5, 14, 1.4, droop=-.25)
    # Reiterated leaders: the mature crown is several flat tables, not a spire.
    leaders = []
    for k in range(4):
        a = k*math.tau/4+rng.uniform(-.4, .4)
        base = along(path, H*rng.uniform(.58, .72))
        reach = R*rng.uniform(.30, .48)
        rise = top-base[2]-k*1.6-rng.uniform(0, 1.2)
        pts = np.array([base+[math.cos(a)*reach*s*s, math.sin(a)*reach*s*s, rise*math.sin(s*math.pi/2)] for s in np.linspace(0, 1, 8)])
        crown.limb(pts, dbh*.2, .05, sides=9)
        leaders.append(pts)
    axes = [path[path[:, 2] >= H*.5]]+leaders

    def shoot(prim, L, t):
        crown.shoots(prim, L, t0=.15, count=int(6+L*2.2), frac=.42, spread=1.05, sag=-.08,
                     normal=flat, spacing=.26, scale=1.3, radius=.012, tilt=.3, dangle=.18, roll=.35)
    for i, axis in enumerate(axes):
        z0, z1 = axis[0, 2], axis[-1, 2]
        if i == 0:
            z0 = H*.5
        tiers = 7 if i == 0 else 4
        span = (z1-z0)
        for tier in range(tiers):
            t = tier/max(1, tiers-1)
            z = z0+span*t+rng.uniform(-.4, .4)*span/tiers
            p = along(axis, min(max(z, axis[0, 2]), axis[-1, 2]))
            # Long horizontal limbs near the top: the crown is wider above.
            env = R*(.45+.55*math.sin(min(1., (z-H*.45)/(H*.5))*math.pi*.55)) if i == 0 else R*rng.uniform(.30, .48)*(1.1-.3*t)
            for arm in range(5 if i == 0 else 3):
                if rng.random() < .22:
                    continue
                a = arm*math.tau/(5 if i == 0 else 3)+tier*2.39996+rng.uniform(-.5, .5)
                L = env*rng.uniform(.5, 1.15)
                prim = curve(p, a, L, lambda u: math.radians(12-26*u), steps=7, rng=rng, wobble=.12)
                crown.limb(prim, max(.03, dbh*.09*(1-.5*t)), .008, sides=6)
                shoot(prim, L, t)
    return H


def spruce(crown, H, R, dbh):
    """A tapered leader above overlapping, swept boughs with hanging skirts."""
    rng = crown.rng
    path = trunk_path(H, rng, lean=(.007, -.004), sinuous=.004)
    bole(crown, path, dbh, top_radius=.012, power=.95)
    dead_stubs(crown, path, 2., H*.25, 16, 1.1, droop=-.54)

    # Work within the spray budget per limb. Randomly subsampling the finished
    # crown leaves bare twigs and can even remove the terminal leader.
    tiers = 27
    for tier in range(tiers):
        t = tier/(tiers-1)
        z = H*(.208+.766*t) + rng.uniform(-.30, .30)
        arms = 5 if tier < 16 else 4
        phase = tier*2.39996 + rng.uniform(-.32, .32)
        reach = R*(1-t)**.84*(.81+.19*math.sin(math.pi*t)) + .22
        for arm in range(arms):
            az = phase + math.tau*arm/arms + rng.uniform(-.23, .23)
            origin = along(path, z + rng.uniform(-.29, .29))
            length = reach*rng.uniform(.76, 1.17)
            # Old limbs bow under their own weight, then turn towards light.
            pitch = -.51 + .85*t**2 + rng.uniform(-.19, .19)
            limb = curve(origin, az, length, lambda u: pitch+.77*u**3,
                         steps=7, rng=rng, wobble=.065)
            crown.limb(limb, .012+.046*(1-t), .005, sides=6)
            across = direction(az+math.pi/2, 0)
            scale = (2.35-.94*t**3)*rng.uniform(.89, 1.11)
            sites = 2+round(2.23*length)
            for k in range(sites):
                u = .11+.82*(k+rng.uniform(.15, .85))/sites
                p, axis = at(limb, u)
                side = 1 if k%2 else -1
                radial = gt.unit(axis + across*side*rng.uniform(.75, 1.45))
                span = length*(.31-.19*u)*rng.uniform(.70, 1.15)
                sag = (1.38-.76*t)*rng.uniform(.70, 1.18)
                tip = p + radial*span - UP*(span*.42*sag)
                mid = p + radial*(span*.52) - UP*(span*.07*sag)
                crown.limb([p, mid, tip], .009, .003, sides=4)
                # A pendant fan below each lateral, flowing in the same
                # direction as its supporting wood.
                down = gt.unit(radial - UP*sag)
                crown.spray(tip, down, rotate(flat(down, side), down, side*.9),
                            scale*rng.uniform(.84, 1.13))
                if k%2 == 0 and span > .30:
                    curtain = gt.unit(axis*.55 + across*side*.28 - UP*(.93-.55*t))
                    crown.spray(mid, curtain, outward(curtain, side), scale*.96)
            tip, axis = at(limb, 1.)
            crown.spray(tip, axis, flat(axis, 1), scale*.81)
            for side in (-1, 1):
                p, axis = at(limb, .83)
                fan = gt.unit(axis + across*side*.98 - UP*.21)
                crown.spray(p, fan, flat(fan, side), scale*.78)

    for i in range(9):
        tip = direction(i*2.39996, 1.31-.07*i)
        crown.spray(along(path, H-.13*i), tip, flat(tip, 1), .88+.04*i)
    return H


def fir(crown, H, R, dbh):
    rng = crown.rng
    H = H*.85
    path = trunk_path(H, rng, lean=(-.01, .012), sinuous=.004)
    bole(crown, path, dbh, top_radius=.03, power=.9)
    dead_stubs(crown, path, 1.2, H*.12, 18, 1.1, droop=-.3)

    def shoot(prim, L, t):
        # Stiff, flat, dense sprays held level or slightly raised. T46: scale
        # 1.1→1.35 so the sprays clothe the limbs (reference: out/t46/ref/
        # fir_forest.png); bare grey limbs read as sticks at eye height.
        crown.shoots(prim, L, t0=.05, count=int(7+L*5), frac=.45, spread=1.2, sag=.12,
                     normal=flat, spacing=.2, scale=1.35, radius=.009, tilt=.4, dangle=.12, roll=.8)
    # Old subalpine firs have a blunt, rounded top rather than a sharp spire.
    whorls(crown, path, z0=H*.10, z1=H*.97, tiers=38, arms=lambda t: 7 if t < .7 else 5,
           length=lambda t: R*.7*((1-t)**.7*(1-.25*t)+.18*math.sin(t*math.pi))*(.55 if t > .9 else 1)+.3,
           elevation=lambda t, u: math.radians(-14+20*t+10*u*u),
           radius=lambda t: max(.02, dbh*.06*(1-t)), shoot=shoot)
    for k in range(3):
        a = k*math.tau/3+rng.uniform(-.3, .3)
        p = along(path, H*.93)
        pts = curve(p, a, 1.6, lambda u: math.radians(60-25*u), steps=4)
        crown.limb(pts, .05, .01)
        crown.shoots(pts, 1.6, t0=.2, count=5, frac=.5, spread=1.0, sag=.1, normal=flat, spacing=.22, scale=1.0)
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


def build(family, rng, body, H, R, dbh, proto_faces, budget=1_300_000):
    """Author the scaffold; return the height and (point, quat, scale) sprays."""
    crown = Crown(rng, body)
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
