"""Native-scale bank plants for gen_riparian. Each tuft uses native USD meshes."""
import math

import numpy as np
from PIL import Image

from gen_tree import Geometry, unit

Z = np.array([0., 0., 1.])
GOLDEN = 2.39996323
FAMILIES = ('riparian_reed', 'riparian_sword_fern')
VARIANTS = {family + suffix: (family, i) for family in FAMILIES
            for i, suffix in enumerate(('', '_02', '_03'))}


def axis(a):
    return np.array([math.cos(a), math.sin(a), 0.])


def plant_maps(out):
    """Four age bands. UV follows the folded blade from sheath to tip."""
    rng = np.random.default_rng(1718)
    y, x = np.mgrid[:512, :1024]
    u = ((x % 256) + .5) / 256 - .5
    t = 1 - (y + .5) / 512
    for family, colours in [
        ('riparian_reed', [(62, 101, 47), (88, 128, 55), (125, 155, 67), (167, 140, 78)]),
        ('riparian_sword_fern', [(33, 83, 40), (53, 109, 42), (88, 139, 48), (145, 171, 63)]),
    ]:
        rib = np.exp(-(u / .026)**2)
        if family == 'riparian_reed':
            veins = .5 * np.cos(137*u + .9*np.sin(5*t)) + .5 * np.cos(390*u)
            veins += rng.normal(0, .33, (1, 1024))
        else:
            # Lateral veins fork towards the pinna margins.
            phase = 19*t - 2.6*np.abs(u) - 2*u*u
            veins = np.cos(2*np.pi*phase) * .6 + .4*np.cos(4*np.pi*phase)
        grain = rng.normal(0, .023, u.shape)
        relief = .25*rib + .062*veins + grain
        light = .79 + .25*t + .08*np.abs(u) + relief
        rgb = np.asarray(colours)[x//256] * light[..., None]
        rgb[:, :, 0] += 16*rib + 11*t**6
        dy, dx = np.gradient(relief)
        n = np.stack([-dx, dy, np.ones_like(u)], axis=2)
        n /= np.linalg.norm(n, axis=2, keepdims=True)
        Image.fromarray(np.uint8(np.clip(rgb, 0, 255))).save(out / f'{family}-base.png')
        Image.fromarray(np.uint8(127.5*(1+n))).save(out / f'{family}-normal.png')

    # The culm wraps in V. Pale tips on individual spikelets break up the
    # outlines of the flower heads against the darker stem and rachis.
    y, x = np.mgrid[:256, :128]
    for name, colour in [('culm', (115, 131, 54)), ('rachis', (101, 130, 54)),
                         ('floret', (182, 150, 99)), ('seed', (154, 112, 65))]:
        grain = rng.normal(0, .025, x.shape)
        fibres = rng.normal(0, .046, (1, 128))
        field = .96 + .05*np.cos(x*2.4) + .04*np.cos(y*math.pi/32) + fibres + grain
        if name in ('floret', 'seed'):
            field += .27*(.5-y/256)
        rgb = np.clip(field[..., None]*np.array(colour), 0, 255)
        Image.fromarray(np.uint8(rgb)).save(out / f'riparian-{name}.png')


def strip(g, rows, band):
    """Rows run across a blade. Reserve gutter texels between age bands."""
    start = len(g.points)
    width = len(rows[0][1])
    for j, (t, points) in enumerate(rows):
        for k, point in enumerate(points):
            g.points.append(tuple(point))
            g.uvs.append(((band + .03 + .94*k/(width-1))/4, .01 + .98*t))
            if j and k:
                a = start + (j-1)*width + k-1
                g.indices.extend([a, a+1, a+width+1, a, a+width+1, a+width])


def blade(g, base, az, length, width, pitch, bend, band, rng):
    twist = rng.uniform(-1.35, 1.35)
    sweep = rng.uniform(-.32, .32)
    path = base.copy()
    rows = []
    for j in range(10):
        t = j/9
        direction = axis(az + sweep*t*t)
        if j:
            angle = pitch - bend*(t-1/18)**1.22
            path = path + length/9*(direction*math.cos(angle) + Z*math.sin(angle))
        angle = pitch - bend*t**1.22
        up = Z*math.cos(angle) - direction*math.sin(angle)
        side = np.cross(Z, direction)
        across = side*math.cos(twist*t) + up*math.sin(twist*t)
        fold = up*math.cos(twist*t) - side*math.sin(twist*t)
        w = width*(.55 + .72*math.sin(math.pi*t**.72))*(1-.97*t**2)
        edge = path + fold*w*(.21-.14*t)
        rows.append((t, (edge-across*w*.5, path, edge+across*w*.5)))
    strip(g, rows, band)


def panicle(g, root, wind, length, rng):
    """Curved central rachis, lateral branchlets and tapered spindle-shaped tufts."""
    def center(t):
        return root + length*(Z*(t-.13*t*t) + wind*(.18*t+.49*t*t))

    path = [center(i/10) for i in range(11)]
    g.tube(path, np.linspace(.0032, .00065, 11), sides=4)
    for j, node in enumerate(path[:-1]):
        t = j/10
        for k in range(3):
            radial = axis((3*j+k)*GOLDEN + rng.uniform(-.25, .25))
            arm = length*(radial*rng.uniform(.095, .215) + Z*rng.uniform(.22, .38)
                          + wind*(.12+.21*t))*(1-.68*t)
            g.tube([node, node+arm], [.0015, .0006], sides=3)
            for f in range(5):
                base = node + arm*(.16+.21*f)
                spread = axis(f*GOLDEN+j)
                tip = base + .38*arm + length*(.055*spread + .12*Z + .06*wind)
                across = unit(np.cross(tip-base, spread))*rng.uniform(.0032, .007)
                strip(g, [(0, (base-.08*across, base+.08*across)),
                          (.43, (base+.43*(tip-base)-across, base+.43*(tip-base)+across)),
                          (1, (tip-.04*across, tip+.04*across))], 0)


def reed(variant, rng):
    leaves, stems, flowers = Geometry(), Geometry(), Geometry()
    # Upright flowering stand, low green regrowth, late leaning seed heads.
    count, blooming, height, lean = [(14, 7, 2.38, .11), (16, 0, 1.65, .06),
                                     (12, 5, 2.08, .43)][variant]
    wind = axis(.45)
    for k in range(count):
        az = k*GOLDEN + rng.uniform(-.35, .35)
        radial = axis(az)
        outer = (k/count)**.64
        root = radial*(.035 + .32*outer) + Z*(-.082)
        h = height*rng.uniform(.85, 1.09)*(1-.59*outer**2)
        if k < blooming:
            h += .12
        nodes = int(7 + 2*h)
        phase = rng.uniform(0, 2*math.pi)
        path, radii = [], []
        for j in range(nodes+1):
            t = j/nodes
            p = root + h*(Z*t + wind*lean*t*t + radial*(.08+.32*outer**2)*t**1.65)
            radius = (.007 + h*.002)*(1-.73*t)
            if j:
                path.append(p + .05*(path[-1]-p))
                radii.append(radius*1.19)
            path.append(p)
            radii.append(radius)
            if j == 0 or (k < blooming and j == nodes):
                continue
            # Successive blades alternate, with the free ends turning in the breeze.
            phase += math.pi + rng.uniform(-.32, .32)
            size = (.65+.35*math.sin(math.pi*t)) * rng.uniform(.85, 1.16)
            young = t > .73
            dry = (j <= 2 and variant != 1) or (variant == 2 and rng.random() < .18)
            band = 3 if dry else rng.choice([1, 2] if young else [0, 1])
            blade(leaves, p, phase, size*(.42+.095*h)*min(1., .39+3*t), .052*size,
                  .64+.72*t, rng.uniform(1.3, 2.05)-.57*t+.46*dry, band, rng)
        # A sloping bank can expose the downhill ends of the outer culms.
        # Let each one turn inward below the soil into the buried rhizome.
        stems.tube([radial*.025 - Z*.145, *path], [radii[0]*1.22, *radii], sides=5)
        if k < blooming:
            panicle(flowers, path[-1], wind*(.4 + lean) + radial*.29, rng.uniform(.31, .47), rng)
    return leaves, stems, flowers


def pinna(g, base, along, across, up, reach, width, band, rng, reverse):
    """Broad asymmetric basal ear, recurved outer third and a fine pointed apex."""
    tilt = rng.uniform(.04, .28)
    rows = []
    for s, back, front in [(0, .18, .25), (.13, .45, .69), (.38, .5, .47),
                           (.69, .39, .38), (.91, .18, .2), (1, .02, .02)]:
        center = base + reach*(across*s + along*(.18*s+.24*s*s)
                               + up*(tilt*s-.26*s**3))
        edges = (center-along*width*back, center+along*width*front)
        rows.append((s, edges[::-1] if reverse else edges))
    strip(g, rows, band)


def sword_fern(variant, rng):
    leaves, stems = Geometry(), Geometry()
    # Fountain, narrow upright flush, older low spreading rosette.
    count, length, bend, spread = [(18, .91, 2.12, .28), (14, .78, 1.25, .16),
                                   (20, 1.02, 2.31, .55)][variant]
    stems.tube([-Z*.055, Z*.005, Z*.027, Z*.04], [.031, .04, .032, .013], sides=9)
    for k in range(count):
        age = (k+.5)/count
        az = GOLDEN*k + rng.uniform(-.23, .23)
        radial, side = axis(az), axis(az+math.pi/2)
        distance = length*rng.uniform(.86, 1.08)*(.68+.34*math.sin(age*2.42))
        pitch = (1.37 if variant == 2 else 1.54) - age*spread + rng.uniform(-.12, .09)
        drop = bend*((.32 if variant == 2 else .11)+.93*age**.8)*rng.uniform(.85, 1.09)
        # Keep mature tips above the soil even on the widest skirts.
        drop = min(drop, pitch*1.92)
        yaw = rng.uniform(-.42, .42)
        roll = rng.uniform(-1., 1.)
        path = [Z*.023 + radial*.022*age]
        for j in range(16):
            t = (j+.5)/16
            angle = pitch-drop*t
            path.append(path[-1] + distance/16*(axis(az+yaw*t)*math.cos(angle)
                                                + Z*math.sin(angle)))
        stems.tube(path, np.linspace(.0048, .0007, 17), sides=4)
        pairs = round(distance/.025)
        band = 3 if k == 0 else (2 if age < .25 else rng.choice([0, 1, 1]))
        for j in range(2*pairs):
            t = .135 + .85*j/(2*pairs)
            q = int(t*16)
            along = unit(path[q+1]-path[q])
            base = path[q] + (path[q+1]-path[q])*(16*t-q)
            lateral = unit(np.cross(along, np.cross(side, along)))
            normal = np.cross(lateral, along)
            twist = roll*t + .13*math.sin(t*11)
            across = lateral*math.cos(twist) + normal*math.sin(twist)
            up = normal*math.cos(twist) - lateral*math.sin(twist)
            # Short basal pinnae, nearly parallel flanks, long narrowing tip.
            size = min(1., .39+(t-.135)*4, ((1-t)*3.7)**.73)
            reach = (.048+.032*distance)*size*rng.uniform(.89, 1.09)
            pinna(leaves, base, along, across*(-1 if j%2 else 1), up, reach,
                  .022*(.22+.78*size), band, rng, reverse=(j%2 == 0))
    # A pair of tightly coiled new fronds emerging inside the crown.
    for k in range(2):
        radial = axis(1.3+3*k)
        tip = Z*length*(.48-.15*k) + radial*.094
        path = [Z*.012, tip*.5-radial*.024, tip]
        for j in range(1, 21):
            a = j*.47
            r = .032*(1-.041*j)
            path.append(tip + radial*(.032-r*math.cos(a)) + Z*r*math.sin(a))
        stems.tube(path, np.linspace(.0048, .002, len(path)), sides=5)
    return leaves, stems, None
