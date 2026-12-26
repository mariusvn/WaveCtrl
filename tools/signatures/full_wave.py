#!/usr/bin/env python3
"""What a shape sends back in metric waves, where optics fail: a grid of wires in the place of its skin, currents on the wires and charges
where they meet, solved together (README.md). Needs numpy and scipy.

    python3 full_wave.py [--check] [shape...]     writes results/<shape>.full.csv: azimuth, elevation, then square metres
    for horizontal waves of three frequencies
"""
import os

os.environ.setdefault("OPENBLAS_NUM_THREADS", "2")
os.environ.setdefault("OMP_NUM_THREADS", "2")

import pathlib
import sys
import time

import numpy as np
from scipy.sparse import csr_matrix
from scipy.spatial import cKDTree
from scipy.special import spherical_jn, spherical_yn

HOME = pathlib.Path(__file__).resolve().parent
LIGHT_MPS = 299792458.0
MAGNETIC = 4e-7 * np.pi
ELECTRIC = 1 / (MAGNETIC * LIGHT_MPS**2)
WIRES_A_WAVELENGTH = 8
# The highest frequency that a few minutes allow: a transport is solved at a lower one, where it is as many waves long as a fighter at 200 MHz.
FREQUENCIES_HZ = [200e6, 180e6, 160e6, 140e6, 120e6, 100e6, 85e6, 70e6, 60e6, 50e6]
MOST_WIRES = 5_000
# A grid rings at some frequencies: `pack` keeps the middle one of three.
FREQUENCY_PARTS = [1.0, 0.88, 0.77]
# Of the skin, for a square of any size: what is left under it rings less, and echoes lose less than half a decibel.
SKIN_OHMS = 10.0
MIRROR = np.array([1.0, -1.0, 1.0])


def shape_key(text):
    """The same as `key_of` in shape.rs, for this method."""
    key = 0xCBF29CE484222325
    for line in text.splitlines():
        line = line.strip()
        if line.startswith(("tube ", "wing ", "cavity ")):
            for byte in (" ".join(line.split()) + "\n").encode():
                key = ((key ^ byte) * 0x100000001B3) % 2**64
    return f"{key:016x}"


def numbers(text):
    return np.array([float(number) for number in text.split(",")])


class Grid:
    def __init__(self):
        self.nodes, self.wires, self.skin, self.roots = [], [], [], []
        # of each node, the tube it belongs to, or -1
        self.owners, self.tubes = [], []

    def node(self, place):
        self.nodes.append(np.asarray(place, float))
        self.owners.append(self.current)
        return len(self.nodes) - 1

    def add_tube(self, words, step_m):
        exponent, words = float(words[0]), words[1:]
        side_m = float(words.pop(0)[1:]) if words[0].startswith("y") else 0.0
        sections = np.array([numbers(word) for word in words])
        self.current = len(self.tubes)
        self.tubes.append((sections, exponent, side_m))
        # rings are as far apart along the skin as wires are long, blunt ends included
        fine_x = np.unique(np.concatenate([np.linspace(sections[0, 0], sections[-1, 0], 400), sections[:, 0]]))
        fine_width, fine_height = (np.interp(fine_x, sections[:, 0], sections[:, value]) for value in (2, 3))
        along_m = np.concatenate([[0], np.cumsum(np.hypot(np.diff(fine_x), np.diff((fine_width + fine_height) / 2)))])
        count = max(2, round(along_m[-1] / step_m))
        x = np.interp(np.linspace(0, along_m[-1], count + 1), along_m, fine_x)
        middle_z, half_width, half_height = (np.interp(x, sections[:, 0], sections[:, value]) for value in (1, 2, 3))
        if max(half_width.max(), half_height.max()) < 0.45 * step_m:
            line = [self.node((x[index], side_m, middle_z[index])) for index in range(count + 1)]
            self.wires += zip(line, line[1:])
            self.skin += line
            return
        squared = lambda part: np.where(np.abs(part) < 1e-9, 0.0, np.sign(part) * np.abs(part) ** (2 / exponent))
        former = None
        for index in range(count + 1):
            middle = (x[index], side_m, middle_z[index])
            around_m = np.pi * (half_width[index] + half_height[index])
            if around_m < 2 * step_m:
                ring = [self.node(middle)]
            else:
                # one node at the top and one at the bottom, so that no wire crosses the plane of symmetry
                angles = np.pi / 2 + 2 * np.pi * np.arange(around := max(4, 2 * round(around_m / step_m / 2))) / around
                ring = [self.node((x[index], side_m + half_width[index] * squared(np.cos(angle)), middle_z[index] + half_height[index] * squared(np.sin(angle)))) for angle in angles]
                self.wires += [(ring[place], ring[(place + 1) % around]) for place in range(around)]
                if index in (0, count):
                    self.wires += [(ring[place], ring[-place]) for place in range(1, around // 2)] if around_m < 7 * step_m else self.close(ring, middle, step_m)
            if former:
                many, few = (former, ring) if len(former) >= len(ring) else (ring, former)
                self.wires += [(node, few[round(place * len(few) / len(many)) % len(few)]) for place, node in enumerate(many)]
            self.skin += ring
            former = ring

    def close(self, ring, middle, step_m):
        """A flat end wider than a wire: smaller and smaller rings."""
        wires = []
        while len(ring) > 1:
            places = np.array([self.nodes[node] for node in ring])
            radius_m = np.linalg.norm(places - middle, axis=1).mean()
            left_part = 1 - step_m / radius_m
            if left_part * radius_m * 2 * np.pi < 3 * step_m:
                inner = [self.node(middle)]
            else:
                count = max(4, 2 * round(len(ring) * left_part / 2))
                chosen = [round(place * len(ring) / count) % len(ring) for place in range(count // 2 + 1)]
                # both sides alike
                chosen += [-place % len(ring) for place in reversed(chosen[1:-1])]
                inner = [self.node(middle + (places[place] - middle) * left_part) for place in chosen]
                wires += [(inner[place], inner[(place + 1) % len(inner)]) for place in range(len(inner))]
            wires += [(node, inner[round(place * len(inner) / len(ring)) % len(inner)]) for place, node in enumerate(ring)]
            ring = inner
        return wires

    def add_wing(self, words, step_m):
        self.current = -1
        root, tip, root_chord_m, tip_chord_m = numbers(words[1]), numbers(words[2]), float(words[3]), float(words[4])
        spanwise = max(1, round(np.linalg.norm((tip - root)[1:]) / step_m))
        chordwise = max(1, round((root_chord_m + tip_chord_m) / 2 / step_m))
        former = None
        for index in range(spanwise + 1):
            part = index / spanwise
            nose, chord_m = root + (tip - root) * part, root_chord_m + (tip_chord_m - root_chord_m) * part
            row = [self.node(nose + [chord_m * place / chordwise, 0, 0]) for place in range(chordwise + 1)]
            self.wires += zip(row, row[1:])
            if former:
                self.wires += zip(former, row)
            else:
                self.roots.append(row)
            former = row


def is_inside(places, tube):
    """Well under the skin of a tube, or of its image."""
    sections, exponent, side_m = tube
    middle_z, half_width, half_height = (np.interp(places[:, 0], sections[:, 0], sections[:, value], left=0, right=0) for value in (1, 2, 3))
    is_in = np.zeros(len(places), bool)
    for side in {side_m, -side_m}:
        across, up = np.abs(places[:, 1] - side) / np.maximum(half_width, 1e-6), np.abs(places[:, 2] - middle_z) / np.maximum(half_height, 1e-6)
        is_in |= (half_width > 0) & (across**exponent + up**exponent < 0.85**exponent)
    return is_in


def read_grid(text, step_m):
    """The right half and what is on the plane of symmetry; the left half is its image."""
    grid = Grid()
    for line in text.splitlines():
        words = line.split()
        if words and words[0] == "tube":
            grid.add_tube(words[3:], step_m)
        elif words and words[0] == "wing":
            grid.add_wing(words[3:], step_m)
    places, owners, wires = np.array(grid.nodes), np.array(grid.owners), np.array(grid.wires)
    # no wave goes under the skin: a grid there would only ring
    is_hidden = np.zeros(len(places), bool)
    for index, tube in enumerate(grid.tubes):
        is_hidden |= (owners != index) & is_inside(places, tube)
    wires = wires[~is_hidden[wires].all(axis=1)]
    skin = np.array([node for node in grid.skin if not is_hidden[node]], int)
    if len(skin):
        # what goes through a skin, and the roots of wings and fins, hold to its nearest node
        distances_m, nearest = cKDTree(places[skin]).query(places)
        roots = np.array([node for row in grid.roots for node in row if not is_hidden[node] and 1e-6 < distances_m[node] < 1.5 * step_m], int)
        wires = np.where(is_hidden[wires], skin[nearest[wires]], wires)
        wires = np.concatenate([wires, np.c_[roots, skin[nearest[roots]]]])
    return half_of(places, wires, 0.3 * step_m)


def half_of(places, wires, weld_m):
    places[np.abs(places[:, 1]) < 0.7 * weld_m, 1] = 0.0
    # nodes nearer than that are one
    parent = np.arange(len(places))

    def first(node):
        while parent[node] != node:
            parent[node] = parent[parent[node]]
            node = parent[node]
        return node

    for a, b in sorted(cKDTree(places).query_pairs(weld_m)):
        a, b = first(a), first(b)
        if a != b:
            # the one on the plane stays
            stays, goes = sorted((a, b), key=lambda node: (abs(places[node, 1]), node))
            parent[goes] = stays
    parent = np.array([first(node) for node in range(len(places))])
    wires = np.sort(parent[wires], axis=1)
    wires = np.unique(wires[wires[:, 0] != wires[:, 1]], axis=0)
    wires = wires[(places[wires, 1] >= 0).all(axis=1)]
    kept, wires = np.unique(wires, return_inverse=True)
    return places[kept], wires.reshape(-1, 2)


def kernel(distance_squared, wave_number, radius_m):
    distance_m = np.sqrt(np.maximum(distance_squared, 0) + radius_m**2).astype(np.float32)
    return np.exp(-1j * wave_number * distance_m) / (4 * np.pi * distance_m)


def own_kernel(length_m, wave_number, radius_m):
    return (2 * (np.log(2 * length_m / radius_m) - 1) / length_m - 1j * wave_number) / (4 * np.pi)


def distances_squared(a, b):
    return ((a**2).sum(1)[:, None] + (b**2).sum(1)[None] - 2 * a @ b.T).astype(np.float32)


def interactions(places, wires, seen_places, wave_number, radius_m, is_on_plane, is_itself):
    """Between the wires and those of another structure alike: through their currents, then
    the potential that a charge at each node gives to each node."""
    count = len(wires)
    start, end = places[wires[:, 0]], places[wires[:, 1]]
    seen_start, seen_end = seen_places[wires[:, 0]], seen_places[wires[:, 1]]
    lines, lengths_m = end - start, np.linalg.norm(end - start, axis=1)
    points = [0.5 - 0.5 / np.sqrt(3), 0.5 + 0.5 / np.sqrt(3)]
    magnetic = np.zeros((count, count), np.complex64)
    for part in points:
        for seen_part in points:
            magnetic += kernel(distances_squared(start + lines * part, seen_start + (seen_end - seen_start) * seen_part), wave_number, radius_m) / 4
    if is_itself:
        magnetic[np.arange(count), np.arange(count)] = own_kernel(lengths_m, wave_number, radius_m)
    magnetic *= (lines @ (seen_end - seen_start).T).astype(np.float32)

    # the charge of a node lies on the halves of the wires that meet there
    near = lambda a, b: np.concatenate([a * 0.75 + b * 0.25, b * 0.75 + a * 0.25])
    halves, seen_halves = near(start, end), near(seen_start, seen_end)
    owners, half_m = np.concatenate([wires[:, 0], wires[:, 1]]), np.concatenate([lengths_m, lengths_m]) / 2
    is_shared = np.concatenate([is_on_plane, is_on_plane])
    # what lies on the plane is counted once here and once in the image
    weights = np.where(is_shared, 0.5, 1.0) * half_m
    shares = (weights / np.bincount(owners, weights)[owners]).astype(np.float32)
    gather = csr_matrix((shares, (owners, np.arange(2 * count))), shape=(len(places), 2 * count))
    potential = np.zeros((len(places), len(places)), np.complex64)
    for first in range(0, 2 * count, 2000):
        some = np.arange(first, min(first + 2000, 2 * count))
        block = kernel(distances_squared(halves[some], seen_halves), wave_number, radius_m).astype(np.complex64)
        same = some if is_itself else some[is_shared[some]]
        block[same - first, same] = own_kernel(half_m[same], wave_number, radius_m)
        potential += gather[:, some] @ (gather @ block.T).T
    return magnetic, potential


def solve(places, wires, frequency_hz, towards, fields):
    """Square metres in each direction, for waves whose electric field lies along `fields`."""
    wave_number, pulsation = 2 * np.pi * frequency_hz / LIGHT_MPS, 2 * np.pi * frequency_hz
    # as much metal as the skin it stands for
    radius_m = np.median(np.linalg.norm(places[wires[:, 1]] - places[wires[:, 0]], axis=1)) / (2 * np.pi)
    is_on_plane = (np.abs(places[wires, 1]) < 1e-9).all(axis=1)
    here = interactions(places, wires, places, wave_number, radius_m, is_on_plane, True)
    there = interactions(places, wires, places * MIRROR, wave_number, radius_m, is_on_plane, False)
    # a node on the plane has wires on both sides: its charge and its potential are the mean of the two
    for nodes in (np.s_[places[:, 1] == 0], np.s_[:, places[:, 1] == 0]):
        here[1][nodes] = there[1][nodes] = (here[1][nodes] + there[1][nodes]) / 2
    count = len(wires)
    ends = csr_matrix((np.repeat([-1.0, 1.0], count).astype(np.float32), (np.tile(np.arange(count), 2), wires.T.ravel())), shape=(count, len(places)))
    between_ends = lambda potential: ends @ (ends @ potential.T).T
    lines, middles = places[wires[:, 1]] - places[wires[:, 0]], places[wires].mean(axis=1)

    def excitation(mirror):
        along, phases = (lines * mirror) @ towards.T, wave_number * ((middles * mirror) @ towards.T)
        return ((lines * mirror) @ fields.T * np.exp(1j * phases) * np.sinc(along * wave_number / 2 / np.pi)).astype(np.complex64)

    # a wire carries the current of a strip as wide as the grid
    lengths_m = np.linalg.norm(lines, axis=1)
    losses = SKIN_OHMS * lengths_m / (2 * np.pi * radius_m)
    direct, mirrored = excitation(1.0), excitation(MIRROR)
    echo = 0
    # currents alike on both sides, then opposite
    for sign in (1, -1):
        total = 1j * pulsation * MAGNETIC * (here[0] + sign * there[0] * ~is_on_plane) - 1j / (pulsation * ELECTRIC) * (
            between_ends(here[1] + sign * there[1])) * np.where(is_on_plane, 0.5, 1.0)
        total[np.arange(len(wires)), np.arange(len(wires))] += losses
        source = (direct + sign * mirrored) / 2
        kept = np.arange(len(wires)) if sign == 1 else np.flatnonzero(~is_on_plane)
        if len(kept) == 0:
            continue
        currents = np.linalg.solve(total[np.ix_(kept, kept)].astype(np.complex64), source[kept])
        echo = echo + (currents * source[kept] * np.where(is_on_plane, 1, 2)[kept, None]).sum(axis=0)
    return 4 * np.pi * np.abs(1j * pulsation * MAGNETIC / (4 * np.pi) * echo) ** 2


def directions():
    azimuths_deg, elevations_deg = np.meshgrid(np.arange(0, 180.1, 2.5), np.arange(-85, 86, 10))
    azimuth, elevation = np.radians(azimuths_deg.ravel()), np.radians(elevations_deg.ravel())
    towards = np.c_[-np.cos(elevation) * np.cos(azimuth), np.cos(elevation) * np.sin(azimuth), np.sin(elevation)]
    horizontal = np.cross([0.0, 0.0, 1.0], towards)
    return azimuths_deg.ravel(), elevations_deg.ravel(), towards, horizontal / np.linalg.norm(horizontal, axis=1)[:, None]


def compute(path):
    text = path.read_text()
    result = HOME / "results" / f"{path.stem}.full.csv"
    key = shape_key(text)
    if "\nflat_m2 " in text or (result.exists() and result.read_text().split("\n", 1)[0] == f"# {key}"):
        return
    start = time.time()
    for frequency_hz in FREQUENCIES_HZ:
        if len(read_grid(text, LIGHT_MPS / frequency_hz / WIRES_A_WAVELENGTH)[1]) <= MOST_WIRES:
            break
    azimuths_deg, elevations_deg, towards, horizontal = directions()
    echoes_m2 = []
    for part in FREQUENCY_PARTS:
        places, wires = read_grid(text, LIGHT_MPS / (frequency_hz * part) / WIRES_A_WAVELENGTH)
        echoes_m2.append(solve(places, wires, frequency_hz * part, towards, horizontal))
    rows = "".join(f"{azimuth},{elevation},{first:.4f},{second:.4f},{third:.4f}\n" for azimuth, elevation, first, second, third in zip(azimuths_deg, elevations_deg, *echoes_m2))
    result.parent.mkdir(exist_ok=True)
    unfinished = result.with_suffix(".part")
    unfinished.write_text(f"# {key}\n# {frequency_hz / 1e6:.0f} MHz and less\n{rows}")
    unfinished.rename(result)
    print(f"{path.stem}: {frequency_hz / 1e6:.0f} MHz, {time.time() - start:.0f} s", flush=True)


def exact_sphere_m2(size):
    """Mie's series for a sphere of 1 m, `size` waves around."""
    order = np.arange(1, int(size + 15))
    first, second = spherical_jn(order, size), spherical_yn(order, size)
    outgoing = first + 1j * second
    first_slope = size * spherical_jn(order - 1, size) - order * first
    outgoing_slope = size * (spherical_jn(order - 1, size) + 1j * spherical_yn(order - 1, size)) - order * outgoing
    return np.pi / size**2 * abs(((-1.0) ** order * (2 * order + 1) * (first / outgoing - first_slope / outgoing_slope)).sum()) ** 2


def check():
    """A sphere, against the exact answer; then a fighter cut finer."""
    angles = np.pi * np.arange(25) / 24
    ball = "tube ball - 2 " + " ".join(f"{1 - np.cos(angle)},0,{max(np.sin(angle), 1e-4)},{max(np.sin(angle), 1e-4)}" for angle in angles)
    _, _, towards, horizontal = directions()
    for size in (1.0, 2.0, 3.0, 4.0, 5.0):
        frequency_hz = size * LIGHT_MPS / (2 * np.pi)
        places, wires = read_grid(ball, min(2 * np.pi / size / 10, 0.3))
        found_db = 10 * np.log10(solve(places, wires, frequency_hz, towards[::50], horizontal[::50]))
        print(f"sphere, {size:.0f} waves around, {len(wires)} wires on one side: {found_db.min():.1f} to {found_db.max():.1f} dBsm, exact {10 * np.log10(exact_sphere_m2(size)):.1f}")


if __name__ == "__main__":
    chosen = [word for word in sys.argv[1:] if not word.startswith("-")]
    if "--check" in sys.argv:
        check()
    else:
        for path in sorted((HOME / "shapes").glob("*.txt")):
            if not chosen or path.stem in chosen:
                compute(path)
