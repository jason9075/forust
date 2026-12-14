"""Areca catechu for the lowland understory. Local fronds grow along +Y."""
import math

import numpy as np
from PIL import Image

import close_foliage as cf
import gen_tree as gt
from tree_forms import UP, at, curve, direction, quat


# Length, leaflet pairs, initial pitch, terminal pitch, blade spread.
# A rising spear gradually opens into a heavier, recurved outer frond.
FRONDS = (
    (1.86, 18, 87, 72, .15),
    (2.20, 26, 79, 21, .74),
    (2.46, 29, 68, -28, 1.),
    (2.55, 30, 46, -59, 1.),
    (2.30, 26, 22, -85, .94),
)


def leaflet(g, origin, axis, normal, length, width, fall, twist):
    """Fold the scan along its midrib and roll towards the free tip."""
    box, size = cf.unit_bounds('areca_leaf', 0)
    u0, v0, u1, v1 = np.asarray(box)/size
    right = gt.unit(np.cross(axis, normal))
    base = len(g.points)
    for j in range(5):
        t = j/4
        # The tip bends under gravity even on a near-vertical frond.
        centre = origin + length*(axis*t - UP*fall*t*t)
        tangent = gt.unit(axis - UP*2*fall*t)
        n = gt.unit(np.cross(right, tangent))
        cross = np.cross(tangent, n)
        lateral = math.cos(twist*t)*cross + math.sin(twist*t)*n
        up = np.cross(lateral, tangent)
        for i in (-1, 0, 1):
            edge = lateral*i - up*.23*abs(i)*math.sin(math.pi*t)
            g.points.append(tuple(centre + edge*width*.5))
            g.normals.append(tuple(gt.unit(up + lateral*.23*i*math.sin(math.pi*t))))
            g.uvs.append((u0+(u1-u0)*(i+1)*.5, 1-v1+(v1-v0)*t))
        if j:
            for a in (base+3*j-3, base+3*j-2):
                g.indices.extend([a, a+1, a+4, a, a+4, a+3])
    # Keep the complete blade and its actual root and tip in all whole LODs.
    g.cards.append([base, base+2, base+14, base+12])


def frond(index, rng):
    length, pairs, pitch, end, spread = FRONDS[index]
    path = curve(np.zeros(3), math.pi/2, length,
                 lambda t: math.radians(pitch+(end-pitch)*t**1.18), steps=16)
    g = gt.Geometry()
    g.tube(path, np.linspace(.031, .003, len(path)), sides=6)
    g.uvs[:] = [cf.opaque_uv('areca_leaf', 0)]*len(g.points)
    # Opposite vertices on the tube make a continuous tapered strip.
    for a in range(0, 16*7, 14):
        g.cards.append([a, a+3, a+17, a+14])

    for side in (-1, 1):
        for j in range(pairs):
            # Offsets break up the regular comb, without crossing neighbours.
            t = .115+.865*(j+.20*side+rng.uniform(-.18, .18))/(pairs-1)
            origin, tangent = at(path, t)
            normal = np.cross([1., 0., 0.], tangent)
            sweep = math.radians((68-29*t+5*math.sin(33*t+side)+rng.uniform(-6, 6))*spread)
            lift = (rng.uniform(.08, .36)+.12*math.cos(38*t+side))*spread
            axis = gt.unit(math.cos(sweep)*tangent + [side*math.sin(sweep), 0, 0] + lift*normal)
            span = (.19+.48*math.sin(math.pi*t)**.75)*rng.uniform(.85, 1.10)
            # The last few pinnae are broader and tend to stay joined.
            width = rng.uniform(.048, .079)*(.6+.4*spread)*(1+.35*(t > .87))
            fall = rng.uniform(.28, .55)*spread if index else .06
            leaflet(g, origin, axis, normal, span, width, fall, side*rng.uniform(-.58, .42))
    return g


def crown_map(out, name, variant):
    """Longitudinal sheath fibres on the left, ripening fruit on the right."""
    path = out/'textures'/f'{name}-crown.png'
    path.parent.mkdir(parents=True, exist_ok=True)
    y, x = np.mgrid[0:256, 0:256]/256
    grain = np.random.default_rng(73).normal(size=(1, 256))
    sheen = .94 + .065*grain + .04*np.cos(113*x+4*y)
    sheath = np.array([116, 153, 56])*sheen[..., None]
    sheath += y[..., None]*np.array([29, -19, 7])
    colour = [216, 107, 23] if variant == 1 else [139, 166, 46]
    fruit = np.array(colour)*(.91+.12*np.sin(6*y)+.08*np.cos(59*x))[..., None]
    rgb = np.where((x < .5)[..., None], sheath, fruit)
    Image.fromarray(np.uint8(np.clip(rgb, 0, 255))).save(path)
    maps = {'base_color': path.relative_to(out).as_posix()}
    if variant != 2:
        # Subtle vertical ridges on the stalk and a smoother fruit skin.
        slope = np.gradient(rgb[..., 1], axis=1)*.012
        n = np.stack([-slope, np.zeros_like(x), np.ones_like(x)], axis=-1)
        n /= np.linalg.norm(n, axis=-1, keepdims=True)
        for role, pixels in [('normal', 127.5*(n+1)), ('roughness', np.where(x < .5, 164, 110))]:
            target = path.with_name(path.stem+'-'+role+'.png')
            Image.fromarray(np.uint8(pixels)).save(target)
            maps[role] = target.relative_to(out).as_posix()
    return maps


def tube(g, points, radii, sides, *, fruit=False, stem=False):
    # Keep all rings within their half of the shared atlas.
    start = len(g.points)
    g.tube(points, radii, sides)
    offset = .54 if fruit else .04
    g.uvs[start:] = [(offset+.42*j/sides, .06+.88*i/(len(points)-1))
                     for i in range(len(points)) for j in range(sides+1)]
    # Keep the stalks continuous at distance. A single broad face represents
    # each small fruit between the two end rings.
    if stem or fruit:
        stride, half = sides+1, sides//2
        step = len(points)-1 if fruit else 1
        for i in range(0, len(points)-1, step):
            a, b = start+i*stride, start+(i+step)*stride
            g.cards.append([a, a+half, b+half, b])


def bunch(rng):
    """One hanging fruit cluster shared by the two sides of the mature crown."""
    shaft = gt.Geometry()
    base = np.zeros(3)
    az = math.pi/2
    path = curve(base, az, .53, lambda t: -.15-1.34*t, steps=6)
    tube(shaft, path, np.linspace(.021, .008, len(path)), sides=6, stem=True)
    for j in range(5):
        p, _ = at(path, .37+j*.15)
        a = az + j*2.40
        sprig = curve(p, a, rng.uniform(.14, .21), lambda t: -.73-.78*t, steps=3)
        tube(shaft, sprig, [.009, .007, .006, .004], sides=6, stem=True)
        for i in range(3):
            q, _ = at(sprig, .24+.38*i)
            axis = direction(a+i*2.4, -.83)
            r = rng.uniform(.020, .026)
            tube(shaft, [q+axis*r*s for s in (0, .86, 1.94, 2.75)],
                 [r*s for s in (.52, 1., .93, .48)], sides=8, fruit=True)
    return shaft


def build(variant, rng, body, shaft):
    # Clear bole, green sheath, lateral offset, frond size and opening order.
    height, collar, lean, scale, ages = {
        1: (9.85, 1.18, (.37, .12), 1., (0, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4)),
        2: (4.62, .81, (-.34, .21), .81, (0, 1, 1, 1, 2, 2, 2, 3, 3)),
        3: (12.30, 1.32, (1.64, -.42), 1.06, (0, 1, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4)),
    }[variant]
    radius = .079 if variant == 2 else .096
    # A flared foot, a bowed stem and an upright recovery at the neck.
    # The bark tile contains sixteen leaf scars. Space them further up the stem.
    z = np.r_[0., .09, .23, .42, np.linspace(.67, height, 26)]
    t = z/height
    bend = t*t*(3-2*t)
    path = np.column_stack([lean[0]*bend+.105*np.sin(2*math.pi*t),
                            lean[1]*bend+.08*np.sin(math.pi*t), z])
    radii = radius*(1+.76*np.exp(-z/.20)-.19*t+.04*np.sin(11*t))
    body.tube(path, radii, sides=16, repeat_m=1.87)
    top = path[-1]
    neck = [top+UP*collar*t for t in (-.02, .025, .12, .66, .80, .96, 1.)]
    tube(shaft, neck, [radius*r for r in (.75, 1.06, 1.21, 1.13, 1.02, .58, .24)], sides=16)

    protos = [frond(i, rng) for i in range(max(ages)+1)]
    placements = []
    phase = rng.uniform(0, 2*math.pi)
    for i, age in enumerate(ages):
        az = phase + i*2.39996 + rng.uniform(-.17, .17)
        # The tall profile opens further on the downwind side.
        pitch = rng.uniform(-6, 6) + (7 if variant == 2 else 0)
        if variant == 3:
            pitch -= 12*math.cos(az)
        if age == 0:
            pitch *= .24
        axis = direction(az, math.radians(pitch))
        roll = rng.uniform(-.16, .16)
        normal = UP + direction(az-math.pi/2, 0)*roll
        point = top + UP*collar*(.99-.27*i/(len(ages)-1))
        placements.append((point, quat(axis, normal), scale*rng.uniform(.91, 1.08), age))
    if variant != 2:
        for az in ((-.73, 2.89) if variant == 1 else (-2.23,)):
            placements.append((top-UP*.035, quat(direction(az, 0), UP), rng.uniform(.94, 1.07), len(protos)))
        protos.append(bunch(rng))
    return protos, placements
