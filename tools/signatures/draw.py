#!/usr/bin/env python3
"""Draws shapes from above, from the side and from ahead: python3 draw.py [shape...]. Needs numpy and matplotlib."""
import pathlib
import sys

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

HOME = pathlib.Path(__file__).resolve().parent
COLOURS = {"tube": "#345", "wing": "#06a", "cavity": "#c33", "rotor": "#a70"}


def numbers(text):
    return np.array([float(number) for number in text.split(",")])


def outlines(line):
    """Closed lines of the part, on each side it stands."""
    kind, _, mirror, *words = line.split()
    parts = []
    if kind == "tube":
        exponent = float(words[0])
        side_m = float(words[1][1:]) if words[1].startswith("y") else 0.0
        turn = np.linspace(0, 2 * np.pi, 25)
        squared = lambda part: np.sign(part) * np.abs(part) ** (2 / exponent)
        sections = np.array([numbers(word) for word in words[1:] if not word.startswith("y")])
        for x, z, half_width, half_height in sections:
            parts.append(np.c_[turn * 0 + x, side_m + half_width * squared(np.cos(turn)), z + half_height * squared(np.sin(turn))])
        for across, up in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            parts.append(np.c_[sections[:, 0], side_m + across * sections[:, 2], sections[:, 1] + up * sections[:, 3]])
    elif kind == "wing":
        root, tip = numbers(words[1]), numbers(words[2])
        parts.append(np.array([root, tip, tip + [float(words[4]), 0, 0], root + [float(words[3]), 0, 0], root]))
    else:
        centre, axis = numbers(words[0]), numbers(words[1])
        axis = axis / np.linalg.norm(axis)
        first = np.cross(axis, [0, 0, 1] if abs(axis[2]) < 0.9 else [0, 1, 0])
        first /= np.linalg.norm(first)
        turn = np.linspace(0, 2 * np.pi, 41)[:, None]
        radius_m = float(words[2]) if kind == "rotor" else float(words[3]) / 2
        parts.append(centre + radius_m * (np.cos(turn) * first + np.sin(turn) * np.cross(axis, first)))
    return kind, parts + ([part * [1, -1, 1] for part in parts] if mirror == "m" else [])


def draw(path):
    lines = [line for line in path.read_text().splitlines() if line.startswith(tuple(f"{kind} " for kind in COLOURS))]
    figure, axes = plt.subplots(1, 3, figsize=(18, 7), width_ratios=[1.2, 1.2, 1])
    for line in lines:
        kind, parts = outlines(line)
        for axis, (across, up) in zip(axes, ((0, 1), (0, 2), (1, 2))):
            for part in parts:
                axis.plot(part[:, across], part[:, up], color=COLOURS[kind], lw=0.8)
    for axis, title in zip(axes, ("from above", "from the right", "from behind")):
        axis.set_aspect("equal")
        axis.grid(alpha=0.3)
        axis.set_title(f"{path.stem}, {title}")
    folder = HOME / "drawings"
    folder.mkdir(exist_ok=True)
    figure.tight_layout()
    figure.savefig(folder / f"{path.stem}.png", dpi=70)
    plt.close(figure)


for path in sorted((HOME / "shapes").glob("*.txt")):
    if len(sys.argv) < 2 or path.stem in sys.argv[1:]:
        draw(path)
