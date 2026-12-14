"""Tall bamboo groves, in metres. One PointInstancer shoot per terminal fan."""
from dataclasses import dataclass
import math

import numpy as np

import gen_tree as gt
from tree_forms import UP, at, curve, direction, quat, rotate


@dataclass(frozen=True)
class Grove:
    stems: int
    height: float
    radius: float
    bare: float
    spread: float
    sweep: float
    fork: float


# Sheltered, tall and upright. Shorter, with a fanned-out sunlit edge.
GROVES = {
    'a': Grove(8, 17.6, .078, .46, 1.38, .65, .54),
    'c': Grove(10, 14.4, .069, .35, 2.65, 1.86, .84),
}


def build(rng, body, habit):
    sprays = []
    for i in range(habit.stems):
        angle = i*2.39996+rng.uniform(-.24, .24)
        radial = direction(angle, 0)
        across = direction(angle+math.pi/2, 0)
        distance = math.sqrt(i/(habit.stems-1))
        base = radial*distance*rng.uniform(.94, 1.35)
        height = habit.height*(1-.19*distance**2)*rng.uniform(.86, 1.04)
        radius = habit.radius*height/habit.height*rng.uniform(.92, 1.1)
        spread = radial*distance*habit.spread+across*rng.uniform(-.45, .45)
        bow = direction(rng.uniform(-.31, .31), 0)*habit.sweep*rng.uniform(.62, 1.26)
        bare = habit.bare+rng.uniform(-.08, .07)
        nodes = round(height/.39)
        phase = rng.uniform(0, math.tau)
        path, radii = [base], [radius]
        for j in range(1, nodes+1):
            # Internodes shorten towards the tip, which bends under leaf load.
            s = j/nodes
            t = s+.14*s*(1-s)
            p = base+UP*(height*t)+spread*(.34*t+.66*t**3)+bow*t**5
            axis = gt.unit(p-path[-1])
            r = radius*(1-.18*t-.76*t**3)
            path.extend([p-axis*.032, p-axis*.014, p])
            radii.extend([r, r*1.14, r])
            if t < bare:
                continue
            u = (t-bare)/(1-bare)
            # Alternate nodes carry one long and one subordinate branch.
            # The distal branches turn towards the bent tip of this culm.
            az = phase+j*math.pi+.35*math.sin(8*t)+rng.uniform(-.46, .46)
            length = (.22+1.32*math.sin(math.pi*(.13+.86*u))**.67)*rng.uniform(.72, 1.18)
            for arm in range(2):
                a = az+(-1 if arm else 1)*rng.uniform(.53, 1.23)
                reach = length*(.67 if arm else 1.)
                pitch = rng.uniform(.59, 1.04)+.37*u
                drop = rng.uniform(.97, 1.56)*(1-.53*u**3)
                limb = curve(p, a, reach, lambda v: pitch-drop*v, steps=5)
                body.tube(limb, np.linspace(.012*reach, .002, len(limb)), 5)
                side = direction(a+math.pi/2, 0)
                count = 2+round(3.9*reach)
                for k in range(count):
                    v = .22+.78*k/(count-1)
                    q, tangent = at(limb, v)
                    lateral = (-1)**k*rng.uniform(.53, 1.29) if k+1 < count else 0.
                    fan = gt.unit(tangent+side*lateral-UP*rng.uniform(.02, .58))
                    normal = rotate(UP, fan, rng.uniform(-.93, .93))
                    scale = rng.uniform(1.06, 1.58)*(1-.29*u**5)
                    sprays.append((q, quat(fan, normal), scale))
        sprays.append((path[-1], quat(axis, UP), 1.03))
        body.tube(path, radii, sides=10, repeat_m=1.2)
    return sprays
