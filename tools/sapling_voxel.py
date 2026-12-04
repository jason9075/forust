"""Fit sapling cell opacity to the last mesh's three projected areas.

Read FVOX1 on stdin and return only its alpha channel. Each correction changes
existing optical depth, keeping cell positions and material colours intact.
"""
import struct
import sys
import tempfile
from pathlib import Path

import numpy as np

from preview_lods import AssetPreview


def fit_opacity(volume, cell_size, areas, max_iterations=12):
    # Along each orthographic ray, transmittance is exp(-sum(optical depth)).
    # Its derivative gives cells visible in one view more influence in that
    # view. A single density multiplier would thin the overhead crown too.
    tau = -np.log1p(-np.minimum(volume / 255.0, 0.999))
    for _ in range(max_iterations):
        slopes = []
        errors = []
        for axis, target in enumerate(areas):
            transmission = np.exp(-tau.sum(axis=axis))
            pixel_area = np.prod(np.delete(cell_size, axis))
            errors.append(1 - (1 - transmission).sum() * pixel_area / target)
            slopes.append(np.broadcast_to(np.expand_dims(transmission, axis), tau.shape)
                          * (pixel_area / target))
        if max(map(abs, errors)) < 0.005:
            break
        # Solve for three view weights in the linearized area equations.
        gradients = np.asarray(slopes).reshape(3, -1)
        jacobian = (gradients * tau.ravel()) @ gradients.T
        weights = np.linalg.lstsq(jacobian, errors, rcond=1e-6)[0]
        delta = (weights @ gradients).reshape(tau.shape)
        tau *= np.exp(np.clip(delta, -0.6, 0.6))
        np.minimum(tau, 7.0, out=tau)
    density = np.rint(-np.expm1(-tau) * 255).astype(np.uint8)
    for axis, target in enumerate(areas):
        alpha = 1 - np.prod(1 - density / 255.0, axis=axis)
        ratio = alpha.sum() * np.prod(np.delete(cell_size, axis)) / target
        if not 0.95 < ratio < 1.05:
            raise ValueError(f'quantized voxel/mesh area ratio on axis {axis}: {ratio:.3f}')
    return density


def main():
    path = Path(sys.argv[1])
    header = sys.stdin.buffer.read(128)
    dims = struct.unpack_from('<3I', header, 80)
    if header[:8] != b'FVOX1\0\0\0' or not all(0 < n <= 96 for n in dims):
        raise ValueError('invalid sapling voxel header')
    bounds = np.asarray(struct.unpack_from('<6f', header, 56)).reshape(2, 3)
    cell_size = (bounds[1] - bounds[0]) / dims
    cells = np.frombuffer(sys.stdin.buffer.read(4 * int(np.prod(dims))), np.uint8).reshape(*dims[::-1], 4)
    areas = []
    with tempfile.TemporaryDirectory() as tmp:
        preview = AssetPreview(path, tmp, size=640)
        for direction in [(1e-7, 0, 1), (0, 1, 0), (1, 0, 0)]:
            camera = preview.camera(direction)
            _, mask, _ = preview.draw(whole=preview.whole_count - 1, camera=camera)
            if not mask.any():
                raise ValueError('empty whole-plant projection')
            areas.append(mask.sum() / float(camera[15])**2)
        preview.close()
    # The beech's thin, horizontal tiers need more steps to match side views.
    steps = 48 if path.stem == 'beech_sapling_a' else 12
    sys.stdout.buffer.write(fit_opacity(cells[..., 3], cell_size[::-1], areas, steps).tobytes())


if __name__ == '__main__':
    main()
