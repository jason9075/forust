"""Scaffolds and connected sprays for the lowland fig and pioneer trema."""

import math
from dataclasses import dataclass

import numpy as np
from tree_forms import UP, Crown, along, at, curve, direction, quat, rotate


@dataclass(frozen=True)
class Habit:
    height: float
    radius: float
    dbh: float
    lean: tuple
    # Each leader starts at a fraction of height and has a bearing in degrees,
    # a horizontal reach relative to the radius and a terminal height fraction.
    leaders: tuple
    upright_base: bool = False


HABITS = {
    # Rounded old tree, low spreading grove and a taller forest-grown fig.
    "banyan": (
        Habit(
            15.8,
            8.6,
            1.25,
            (0.46, -0.32),
            (
                (0.17, 192, 0.64, 0.595),
                (0.20, 30, 0.62, 0.59),
                (0.24, 288, 0.66, 0.57),
                (0.29, 133, 0.68, 0.713),
                (0.33, 222, 0.42, 0.72),
                (0.38, 346, 0.23, 0.81),
            ),
        ),
        Habit(
            12.4,
            9.3,
            1.46,
            (1.25, 0.41),
            (
                (0.14, 358, 0.77, 0.42),
                (0.16, 162, 0.71, 0.47),
                (0.20, 249, 0.69, 0.49),
                (0.23, 71, 0.6, 0.65),
                (0.27, 312, 0.45, 0.63),
                (0.30, 145, 0.18, 0.75),
            ),
            upright_base=True,
        ),
        Habit(
            18.6,
            7.4,
            1.05,
            (-0.94, 0.28),
            (
                (0.28, 16, 0.73, 0.51),
                (0.33, 201, 0.69, 0.61),
                (0.36, 126, 0.58, 0.63),
                (0.39, 295, 0.68, 0.68),
                (0.46, 52, 0.28, 0.78),
                (0.52, 229, 0.27, 0.84),
            ),
        ),
    ),
    # Forked crown, leaning gap colonist and slender emergent.
    "trema": (
        Habit(
            13.0,
            5.1,
            0.32,
            (0.47, 0.08),
            (
                (0.32, 197, 0.61, 0.61),
                (0.37, 17, 0.56, 0.725),
                (0.45, 92, 0.55, 0.70),
                (0.50, 276, 0.55, 0.77),
                (0.58, 150, 0.23, 0.85),
            ),
        ),
        Habit(
            10.2,
            5.7,
            0.39,
            (1.32, -0.32),
            (
                (0.19, 31, 0.72, 0.49),
                (0.27, 215, 0.71, 0.64),
                (0.32, 298, 0.58, 0.68),
                (0.40, 122, 0.59, 0.69),
                (0.47, 9, 0.38, 0.82),
            ),
        ),
        Habit(
            16.0,
            4.7,
            0.29,
            (-0.76, 0.53),
            (
                (0.40, 148, 0.54, 0.56),
                (0.48, 311, 0.67, 0.68),
                (0.52, 53, 0.61, 0.73),
                (0.61, 212, 0.56, 0.81),
                (0.68, 356, 0.21, 0.88),
            ),
        ),
    ),
}


def trunk(crown, habit, fig):
    rng, dbh = crown.rng, habit.dbh
    top = habit.height * habit.leaders[-1][0]
    lean = np.array([*habit.lean, 0.0])
    twist = np.cross(UP, lean)
    ts = np.linspace(0, 1, 31)
    path = np.array(
        [
            UP * top * t + lean * (t + 0.13 * math.sin(t * 5)) + twist * 0.24 * t * math.sin(8 * t)
            for t in ts
        ]
    )
    if habit.upright_base:
        # Lean above the broad root collar so the tilted rings don't extend
        # below the soil and lift the tree when placed at its lowest vertex.
        path[:, :2] *= (ts**2 * (3 - 2 * ts))[:, None]
    radii = [dbh * 0.5 * (1 + 0.51 * math.exp(-top * t / 0.45) - 0.46 * t**3) for t in ts]
    crown.body.tube(path, radii, 24 if fig else 14, buttress=True)

    # Exposed ribs turn around the stem and flare into irregular surface roots.
    count = 11 if fig else 5
    for i in range(count):
        az = (i + rng.uniform(-0.23, 0.23)) * math.tau / count
        height = min(top, dbh * rng.uniform(1.4, 3.7))
        run = dbh * rng.uniform(0.94, 1.94)
        bend = rng.uniform(-0.85, 0.85)
        rib = []
        for t in np.linspace(0, 1, 16):
            z = height * (1 - t) ** 3
            radius = dbh * 0.47 * (1 - (1 - t) ** 6) + run * t**4
            rib.append(along(path, z) + direction(az + bend * (1 - t) ** 2, 0) * radius)
        crown.limb(rib, dbh * rng.uniform(0.11, 0.21), 0.009, 8, 1.18)
    return path


def aerial_roots(crown, limb, anchor):
    """A rooted column and finer strands trailing from neighbouring nodes."""
    rng = crown.rng
    start = rng.uniform(0.29, 0.68)
    for i in range(rng.randint(5, 9)):
        p, _ = at(limb, start + rng.uniform(-0.05, 0.05))
        thick = anchor and i == 0
        length = p[2] if thick else p[2] * rng.uniform(0.15, 0.81)
        radius = rng.uniform(0.125, 0.21) if thick else rng.uniform(0.008, 0.033)
        offset = direction(rng.uniform(0, math.tau), 0) * rng.uniform(0.09, 0.29)
        if thick:
            offset -= 0.16 * p * np.array([1.0, 1.0, 0.0])
        side = np.cross(UP, offset)
        path, radii = [], []
        for t in np.linspace(0, 1, 14):
            path.append(
                p
                - UP * length * t
                + offset * (t + 0.15 * math.sin(t * 9))
                + side * math.sin(t * 5) * 0.32
            )
            flare = 1.18 * t**10 + 0.27 * (1 - t) ** 8 if thick else 0.0
            radii.append(radius * (1 - (0.34 if thick else 0.94) * t + flare))
        crown.body.tube(path, radii, 9 if thick else 4)
        if thick:
            # Several strands fuse to the same column before splaying at
            # ground level. Vary the attachment and winding around the axis.
            for j in range(5):
                root = []
                for t in np.linspace(0, 1, 15):
                    pos, _ = at(path, t)
                    outward = direction(j * 2.4 + 1.42 * t, 0.0)
                    reach = radius * (0.86 + 0.33 * math.sin(7 * t + j) + (1 + j * 0.55) * t**7)
                    root.append(pos + outward * reach * min(1.0, 6 * t))
                crown.limb(root, radius * 0.54, radius * 0.22, 6)


def leafy_tip(crown, base, az, size, fig):
    """Arching peripheral shoots. Young tips lift, older laterals hang below."""
    rng = crown.rng
    count = 7 if fig else 6
    for j in range(5):
        yaw = az + (j - 2) * 1.19 + rng.uniform(-0.36, 0.36)
        pitch = rng.uniform(-0.78, 0.82) if fig else rng.uniform(-0.46, 0.62)
        shoot = curve(
            base,
            yaw,
            size * rng.uniform(0.56, 1.06),
            lambda t, pitch=pitch: pitch + 0.51 - 0.96 * t,
            4,
            rng,
            0.23,
        )
        crown.limb(shoot, 0.006, 0.0018, 4)
        for k in range(count):
            p, _ = at(shoot, 0.16 + 0.84 * k / (count - 1))
            spread = (-1 if k % 2 else 1) * rng.uniform(0.48, 1.38) if k < count - 1 else 0.0
            tilt = pitch * 0.7 + rng.uniform(-0.66, 0.36) + 0.063 * k
            axis = direction(yaw + spread, tilt)
            normal = rotate(UP, axis, rng.uniform(-0.86, 0.86))
            crown.spray(p, axis, normal, rng.uniform(1.46, 1.98) if fig else rng.uniform(1.14, 1.61))


def build(family, variant, rng, body):
    fig = family == "banyan"
    habit = HABITS[family][variant - 1]
    crown = Crown(rng, body)
    stem = trunk(crown, habit, fig)
    # Branch length governs cluster spacing, independent of trunk height.
    size = habit.radius / (6.45 if fig else 5.45)
    for index, (start, bearing, reach, end) in enumerate(habit.leaders):
        base = along(stem, start * habit.height)
        az = math.radians(bearing)
        run = habit.radius * reach
        rise = (end - start) * habit.height
        bow = rng.uniform(-0.26, 0.26)
        phase = rng.uniform(0, math.tau)
        primary = []
        for t in np.linspace(0, 1, 19):
            f = math.sin(math.pi * t)
            bend = f * (bow + 0.083 * math.sin(8 * t + phase))
            # Heavy fig limbs flatten mid-span then turn up into the crown.
            z = rise * (t + (0.092 if fig else 0.042) * math.sin(math.tau * t))
            x = t - (0.076 if fig else 0.033) * math.sin(math.tau * t)
            primary.append(
                base + UP * z + run * (direction(az, 0) * x + direction(az + math.pi / 2, 0) * bend)
            )
        r = habit.dbh * (0.287 - 0.012 * index)
        crown.limb(primary, r, 0.019, 12 if fig else 9)
        if fig and index < (3, 4, 2)[variant - 1]:
            aerial_roots(crown, primary, index in ((0, 2), (0, 1, 2), (0,))[variant - 1])

        # Offset forks share the same leader. The first pair fills the shaded
        # underside, the final ascending fork defines the crown silhouette.
        forks = 5 if fig else 4
        for j in range(forks):
            t = 0.36 + 0.64 * j / (forks - 1)
            p, _ = at(primary, t)
            yaw = az + (-1 if j % 2 else 1) * rng.uniform(0.77, 1.62) if j < forks - 1 else az
            length = size * rng.uniform(1.52, 2.39) * (1.2 - 0.34 * t)
            pitch = rng.uniform(0.01, 0.59) + 0.29 * t if j < forks - 1 else rng.uniform(0.62, 1.21)
            if fig:
                if j == 2:
                    pitch += 0.41
                if j == forks - 1:
                    length *= 0.73
                    pitch += 0.12
            fork = curve(p, yaw, length, lambda u, pitch=pitch: pitch + 0.38 - 0.68 * u, 8, rng, 0.18)
            crown.limb(fork, r * (0.55 - 0.39 * t), 0.009, 7)
            for k in range(4):
                q, _ = at(fork, 0.32 + 0.68 * k / 3)
                angle = yaw + (1 if k % 2 else -1) * rng.uniform(0.72, 1.68) if k < 3 else yaw
                lift = rng.uniform(-0.31, 0.79) if fig else rng.uniform(-0.15, 0.55)
                twig = curve(
                    q,
                    angle,
                    size * rng.uniform(0.73, 1.32),
                    lambda u, lift=lift: lift + 0.43 - 0.73 * u,
                    5,
                    rng,
                    0.25,
                )
                crown.limb(twig, 0.015, 0.004, 5)
                leafy_tip(crown, twig[-1], angle, size, fig)
    return [(p, quat(axis, normal), scale) for p, axis, normal, scale, _ in crown.candidates]
