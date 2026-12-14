"""Yushania clumps in metres. Each instanced fork grows along local +Y."""
from dataclasses import dataclass
import math

import numpy as np
from pxr import Gf

import close_foliage as cf
import gen_tree as gt


@dataclass(frozen=True)
class Habit:
    height: float
    diameter: float
    stems: int
    shoots: int
    spread: float
    sweep: float
    bare: float
    pitch: float
    fork: float


# Rounded stand, wind-swept low mat, tall open stand.
HABITS = {
    1: Habit(2.30, .018, 24, 8, .46, .10, .29, 24, .61),
    2: Habit(1.48, .014, 25, 8, .50, .58, .18, 15, .79),
    3: Habit(2.94, .021, 20, 9, .29, .16, .42, 34, .48),
}


def branchlet(rng, habit):
    """Two unequal sprays, alternate blades and one terminal blade per axis."""
    g = gt.Geometry()
    uv = cf.opaque_uv('broad', 3)
    box, size = cf.unit_bounds('broad', 3)
    u0, v0, u1, v1 = np.array(box) / size
    for arm, (base, angle, reach, count) in enumerate([
        (np.zeros(3), -.18, .262, 7),
        (np.array([0., .065, .012]), habit.fork, .154, 5),
    ]):
        axis = np.array([math.sin(angle), math.cos(angle), 0.])
        across = np.array([axis[1], -axis[0], 0.])
        tip = base + reach * axis + [0, 0, -.018 if arm else .008]
        path = [base, (base + tip) * .5 + [0, 0, .012], tip]
        if not arm:
            path.insert(1, np.array([0., .065, .012]))
        cf.stem(g, path, .0017 if arm else .0022, uv, sides=3)
        for i in range(count):
            t = .18 + .82 * i / (count - 1)
            seg = t * (len(path) - 1)
            k = min(int(seg), len(path) - 2)
            root = path[k] + (path[k+1] - path[k]) * (seg-k)
            side = (-1)**(i+arm)
            yaw = side * (1.13 - .66*t + rng.uniform(-.14, .14)) if i < count-1 else .04
            forward = axis * math.cos(yaw) + across * math.sin(yaw)
            right = np.array([forward[1], -forward[0], 0.])
            length = rng.uniform(.154, .203) * (1.1 - .22*t)
            width = length * rng.uniform(.125, .175)
            arch = rng.uniform(.06, .13)
            slope = rng.uniform(-.29, .18) + .23*t
            twist = rng.uniform(-.65, .65)
            # A shallow folded midrib and a twisted tip. The upper-right tile
            # carries the paler terminal leaves, the lower-right mature leaves.
            fresh = .5 if i >= count-2 else 0.
            start = len(g.points)
            for j in range(4):
                s = j/3
                roll = twist*(s-.18)
                lateral = right*math.cos(roll) + [0, 0, math.sin(roll)]
                rise = slope + arch*(3-6*s)
                center = root + length*(forward*s + [0, 0, slope*s + 3*arch*s*(1-s)])
                for col in (-1, 0, 1):
                    fold = .14*math.sin(math.pi*s)
                    point = center + .5*width*(lateral*col - [0, 0, abs(col)*fold])
                    normal = gt.unit(np.cross(lateral - [0, 0, col*fold], forward + [0, 0, rise]))
                    g.points.append(tuple(point))
                    g.normals.append(tuple(normal))
                    g.uvs.append((u0 + (col+1)*.5*(u1-u0), 1-v1 + fresh + s*(v1-v0)))
                if j:
                    for a in (start+3*j-3, start+3*j-2):
                        g.indices.extend([a, a+1, a+4, a, a+4, a+3])
                        g.cards.append([a, a+1, a+4, a+3])
    return g


def clump(rng, body, habit):
    """Return shoot transforms anchored to the actual culm nodes."""
    shoots = []
    for stem in range(habit.stems):
        az = stem*2.39996 + rng.uniform(-.36, .36)
        radial = np.array([math.cos(az), math.sin(az), 0.])
        tangent = np.array([-radial[1], radial[0], 0.])
        r = math.sqrt((stem+rng.random()) / habit.stems)
        base = radial * (.41*r*rng.uniform(.74, 1.18))
        height = habit.height * rng.uniform(.76, 1.) * (1 - .19*r*r)
        radius = .5*habit.diameter*rng.uniform(.72, 1.06)
        lean = radial * habit.spread*r + tangent * rng.uniform(-.16, .16)
        bend = np.array([habit.sweep*rng.uniform(.6, 1.32), 0., 0.])
        phase = rng.uniform(0, math.tau)
        bare = habit.bare * rng.uniform(.74, 1.14)
        path, radii = [base], [radius]
        nodes = []
        # Continue the segmented culm through the leafless lower internodes.
        lower = max(1, round(height*bare/.22))
        for i in range(-lower, habit.shoots):
            u = i / (habit.shoots-1)
            t = bare+(1-bare)*(u + .12*u*(1-u))
            if i < 0:
                t = bare*(1 + i/(lower+1))
            elif i < habit.shoots-1:
                t += rng.uniform(-.014, .014)
            p = base + [0, 0, height*t] + lean*(.54*t+.46*t*t) + bend*t**3
            # Two rings form a slightly raised collar below each branch.
            thick = radius*(1-.79*t**2)
            direction = gt.unit(p-path[-1])
            path.extend([p-direction*.014, p-direction*.009, p])
            radii.extend([thick, thick*1.22, thick])
            if i < 0:
                continue
            nodes.append(len(path)-1)
            theta = phase + i*math.pi + rng.uniform(-.74, .74)
            pitch = habit.pitch + 29*u*u + rng.uniform(-21, 14)
            if i == habit.shoots-1:
                pitch = rng.uniform(58, 83)
            # The low mat bends downwind, including its terminal sprays.
            theta -= habit.sweep * 1.55 * u * math.sin(theta)
            roll = rng.uniform(-44, 44)
            rotation = (Gf.Rotation(Gf.Vec3d(0,1,0), roll) *
                        Gf.Rotation(Gf.Vec3d(1,0,0), pitch) *
                        Gf.Rotation(Gf.Vec3d(0,0,1), math.degrees(theta)-90))
            scale = rng.uniform(.79, 1.17) * (1.12 - .33*u**3)
            shoots.append((p, Gf.Quath(rotation.GetQuat()), scale))

        start = len(body.points)
        body.tube(path, radii, sides=6)
        # Two joined ribbons retain the bow at distance. Rotate the seam so
        # an edge-on view never hides all stems together.
        rings = [start+7*j+stem%3 for j in (0, nodes[len(nodes)//2-1], nodes[-1])]
        for a, b in zip(rings, rings[1:]):
            body.cards.append([a, a+3, b+3, b])
    return shoots
