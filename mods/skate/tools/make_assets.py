#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Generate the skate mod's own assets: the board model and its sounds.

Everything is made here from numbers (no other mod's or game's files):

    python mods/skate/tools/make_assets.py          # writes mods/skate/assets/
    python mods/skate/tools/make_assets.py --check  # fails if the files differ

The output is byte-for-byte reproducible (fixed noise seeds, no timestamps).

Board (assets/meshes/board.glb), in game units (70 to a metre), glTF +Y up, the
deck along Z with its top surface at y = 0, so the mod places it at the deck top:
deck 56 x 14 (80 x 20 cm) with kicked nose and tail, two trucks, four wheels
whose bottoms sit 6.2 below the deck top.
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import wave
from io import BytesIO
from pathlib import Path

HERE = Path(__file__).resolve().parent
ASSETS = HERE.parent / "assets"

# ---------------------------------------------------------------- the board

DECK_LEN = 56.0
DECK_W = 14.0
DECK_THICK = 0.9
TAIL_LEN = 8.0
TAIL_KICK = math.radians(18.0)
TRUCK_AT = 15.5  # along the deck, from its middle
TRUCK_H = 2.7
WHEEL_R = 2.6
WHEEL_W = 2.2
WHEEL_X = 6.3
WHEEL_SIDES = 16

MATERIALS = [
    ("grip", (0.07, 0.07, 0.075, 1.0), 0.0, 0.95),
    ("wood", (0.55, 0.36, 0.2, 1.0), 0.0, 0.7),
    ("truck", (0.62, 0.63, 0.66, 1.0), 0.85, 0.35),
    ("wheel", (0.9, 0.86, 0.74, 1.0), 0.0, 0.6),
]


def rot_x(p, a, pivot):
    y, z = p[1] - pivot[1], p[2] - pivot[2]
    c, s = math.cos(a), math.sin(a)
    return (p[0], pivot[1] + y * c - z * s, pivot[2] + y * s + z * c)


def box(cx, cy, cz, sx, sy, sz, tilt=0.0, pivot=(0.0, 0.0, 0.0)):
    """Triangles (flat-shaded) of a box, optionally tilted about X through pivot."""
    hx, hy, hz = sx / 2, sy / 2, sz / 2
    faces = [
        ((0, 1, 0), [(-hx, hy, -hz), (-hx, hy, hz), (hx, hy, hz), (hx, hy, -hz)]),
        ((0, -1, 0), [(-hx, -hy, -hz), (hx, -hy, -hz), (hx, -hy, hz), (-hx, -hy, hz)]),
        ((1, 0, 0), [(hx, -hy, -hz), (hx, hy, -hz), (hx, hy, hz), (hx, -hy, hz)]),
        ((-1, 0, 0), [(-hx, -hy, -hz), (-hx, -hy, hz), (-hx, hy, hz), (-hx, hy, -hz)]),
        ((0, 0, 1), [(-hx, -hy, hz), (hx, -hy, hz), (hx, hy, hz), (-hx, hy, hz)]),
        ((0, 0, -1), [(-hx, -hy, -hz), (-hx, hy, -hz), (hx, hy, -hz), (hx, -hy, -hz)]),
    ]
    tris = []
    for n, quad in faces:
        pts = [rot_x((cx + x, cy + y, cz + z), tilt, pivot) for x, y, z in quad]
        nn = rot_x(n, tilt, (0.0, 0.0, 0.0))
        tris.append((nn, pts[0], pts[1], pts[2]))
        tris.append((nn, pts[0], pts[2], pts[3]))
    return tris


def wheel(cx, cy, cz):
    """A wheel: a cylinder along X."""
    tris = []
    hw = WHEEL_W / 2
    ring = [(math.cos(2 * math.pi * i / WHEEL_SIDES), math.sin(2 * math.pi * i / WHEEL_SIDES)) for i in range(WHEEL_SIDES)]
    for i in range(WHEEL_SIDES):
        (c0, s0), (c1, s1) = ring[i], ring[(i + 1) % WHEEL_SIDES]
        p = lambda x, c, s: (cx + x, cy + c * WHEEL_R, cz + s * WHEEL_R)
        mid = ((c0 + c1) / 2, (s0 + s1) / 2)
        ml = math.hypot(*mid)
        n = (0.0, mid[0] / ml, mid[1] / ml)
        a, b, c, d = p(-hw, c0, s0), p(hw, c0, s0), p(hw, c1, s1), p(-hw, c1, s1)
        tris.append((n, a, c, b))
        tris.append((n, a, d, c))
        tris.append(((1.0, 0.0, 0.0), (cx + hw, cy, cz), p(hw, c0, s0), p(hw, c1, s1)))
        tris.append(((-1.0, 0.0, 0.0), (cx - hw, cy, cz), p(-hw, c1, s1), p(-hw, c0, s0)))
    return tris


def board_parts():
    mid_len = DECK_LEN - 2 * TAIL_LEN
    y = -DECK_THICK / 2
    grip_t = 0.06
    deck, grip = [], []
    for sign in (1.0, -1.0):
        end = sign * mid_len / 2
        center = end + sign * TAIL_LEN / 2
        tilt = TAIL_KICK * sign * -1.0
        pivot = (0.0, 0.0, end)
        deck += box(0.0, y, center, DECK_W, DECK_THICK - grip_t, TAIL_LEN, tilt, pivot)
        grip += box(0.0, -grip_t / 2, center, DECK_W - 0.3, grip_t, TAIL_LEN - 0.3, tilt, pivot)
    deck += box(0.0, y - grip_t / 2, 0.0, DECK_W, DECK_THICK - grip_t, mid_len)
    grip += box(0.0, -grip_t / 2, 0.0, DECK_W - 0.3, grip_t, mid_len)
    trucks, wheels = [], []
    axle_y = -DECK_THICK - TRUCK_H
    for z in (TRUCK_AT, -TRUCK_AT):
        trucks += box(0.0, -DECK_THICK - 0.35, z, 5.0, 0.7, 5.5)  # baseplate
        trucks += box(0.0, -DECK_THICK - TRUCK_H * 0.55, z, 4.0, TRUCK_H * 0.8, 2.6)  # kingpin block
        trucks += box(0.0, axle_y, z, 2 * WHEEL_X - WHEEL_W, 1.4, 1.6)  # hanger
        for x in (WHEEL_X, -WHEEL_X):
            wheels += wheel(x, axle_y, z)
    return [("grip", grip), ("wood", deck), ("truck", trucks), ("wheel", wheels)]


def glb() -> bytes:
    binary = bytearray()
    views, accessors, meshes, nodes = [], [], [], []

    def add_view(data: bytes, target: int) -> int:
        while len(binary) % 4:
            binary.append(0)
        views.append({"buffer": 0, "byteOffset": len(binary), "byteLength": len(data), "target": target})
        binary.extend(data)
        return len(views) - 1

    mat_index = {name: i for i, (name, *_rest) in enumerate(MATERIALS)}
    for name, tris in board_parts():
        pos, nor = [], []
        for n, a, b, c in tris:
            for p in (a, b, c):
                pos.append(p)
                nor.append(n)
        pv = add_view(b"".join(struct.pack("<3f", *p) for p in pos), 34962)
        nv = add_view(b"".join(struct.pack("<3f", *n) for n in nor), 34962)
        lo = [round(min(p[i] for p in pos), 4) for i in range(3)]
        hi = [round(max(p[i] for p in pos), 4) for i in range(3)]
        accessors.append({"bufferView": pv, "componentType": 5126, "count": len(pos), "type": "VEC3", "min": lo, "max": hi})
        accessors.append({"bufferView": nv, "componentType": 5126, "count": len(nor), "type": "VEC3"})
        meshes.append({"name": name, "primitives": [{"attributes": {"POSITION": len(accessors) - 2, "NORMAL": len(accessors) - 1}, "material": mat_index[name]}]})
        nodes.append({"name": name, "mesh": len(meshes) - 1})
    doc = {
        "asset": {"version": "2.0", "generator": "NVForever skate make_assets.py"},
        "scene": 0,
        "scenes": [{"nodes": [len(nodes)]}],
        "nodes": nodes + [{"name": "board", "children": list(range(len(nodes)))}],
        "meshes": meshes,
        "materials": [
            {"name": n, "pbrMetallicRoughness": {"baseColorFactor": list(c), "metallicFactor": m, "roughnessFactor": r}}
            for n, c, m, r in MATERIALS
        ],
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": len(binary)}],
    }
    js = json.dumps(doc, separators=(",", ":"), sort_keys=True).encode()
    js += b" " * (-len(js) % 4)
    while len(binary) % 4:
        binary.append(0)
    body = struct.pack("<II", len(js), 0x4E4F534A) + js + struct.pack("<II", len(binary), 0x004E4942) + bytes(binary)
    return struct.pack("<III", 0x46546C67, 2, 12 + len(body)) + body


# ---------------------------------------------------------------- sounds

RATE = 22050


class Noise:
    """A fixed-seed generator so the sounds are the same every run."""

    def __init__(self, seed: int):
        self.s = seed & 0xFFFFFFFF

    def __call__(self) -> float:
        self.s = (1664525 * self.s + 1013904223) & 0xFFFFFFFF
        return self.s / 2147483648.0 - 1.0


def lowpass(xs, cutoff):
    a = 1.0 - math.exp(-2 * math.pi * cutoff / RATE)
    out, y = [], 0.0
    for x in xs:
        y += a * (x - y)
        out.append(y)
    return out


def looped(xs, fade):
    """Make xs loop without a click: cross-fade its last `fade` samples into its start."""
    n = len(xs) - fade
    out = xs[:n]
    for i in range(fade):
        t = i / fade
        out[i] = xs[n + i] * (1 - t) + xs[i] * t
    return out


def normalize(xs, peak=0.85):
    m = max(abs(x) for x in xs) or 1.0
    return [x * peak / m for x in xs]


def roll():
    """The wheels on the ground: a rumble with a faint ticking from the wheels."""
    n = Noise(11)
    count = int(RATE * 1.1)
    rumble = lowpass(lowpass([n() for _ in range(count)], 260), 400)
    grit = lowpass([n() for _ in range(count)], 2200)
    xs = [r * 1.0 + g * 0.12 + 0.05 * math.sin(2 * math.pi * 31 * i / RATE) for i, (r, g) in enumerate(zip(rumble, grit))]
    return normalize(looped(xs, int(RATE * 0.1)), 0.7)


def grind():
    """Metal on a rail: bright band of noise with ringing partials, looping."""
    n = Noise(23)
    count = int(RATE * 1.1)
    hiss = [a - b for a, b in zip(lowpass([n() for _ in range(count)], 3500), lowpass([n() for _ in range(count)], 900))]
    xs = [h + 0.18 * math.sin(2 * math.pi * 1310 * i / RATE) + 0.1 * math.sin(2 * math.pi * 2270 * i / RATE) for i, h in enumerate(hiss)]
    return normalize(looped(xs, int(RATE * 0.1)), 0.6)


def hit(seed, secs, body_hz, ring_hz, decay, noise_amt, peak):
    n = Noise(seed)
    count = int(RATE * secs)
    out = []
    for i in range(count):
        t = i / RATE
        env = math.exp(-t * decay)
        s = 0.6 * math.sin(2 * math.pi * body_hz * t) + 0.4 * math.sin(2 * math.pi * ring_hz * t) * math.exp(-t * decay * 2)
        out.append((s + noise_amt * n()) * env)
    return normalize(out, peak)


def pop():
    """The tail striking the ground: a hard wooden clack."""
    return hit(5, 0.18, 380, 1450, 38, 0.55, 0.9)


def land():
    """All four wheels down: a thud under a clack."""
    a = hit(7, 0.35, 120, 900, 14, 0.4, 0.9)
    b = hit(8, 0.35, 420, 1600, 30, 0.3, 0.5)
    return normalize([x + y for x, y in zip(a, b)], 0.9)


def push():
    """A shoe scuffing the ground."""
    n = Noise(13)
    count = int(RATE * 0.22)
    xs = lowpass([n() for _ in range(count)], 1800)
    return normalize([x * math.sin(math.pi * i / count) ** 2 for i, x in enumerate(xs)], 0.5)


def bail():
    """Body and board tumbling: a few uneven thuds."""
    out = [0.0] * int(RATE * 0.8)
    for k, (at, hz) in enumerate([(0.0, 95), (0.16, 140), (0.31, 110), (0.5, 380)]):
        h = hit(31 + k, 0.3, hz, hz * 6.5, 16, 0.5, 1.0 if k < 3 else 0.6)
        start = int(at * RATE)
        for i, x in enumerate(h):
            if start + i < len(out):
                out[start + i] += x
    return normalize(out, 0.9)


def wav(xs) -> bytes:
    buf = BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(b"".join(struct.pack("<h", int(max(-1.0, min(1.0, x)) * 32767)) for x in xs))
    return buf.getvalue()


def outputs() -> dict[str, bytes]:
    return {
        "meshes/board.glb": glb(),
        "sounds/roll.wav": wav(roll()),
        "sounds/grind.wav": wav(grind()),
        "sounds/pop.wav": wav(pop()),
        "sounds/land.wav": wav(land()),
        "sounds/push.wav": wav(push()),
        "sounds/bail.wav": wav(bail()),
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--check", action="store_true", help="fail if the files on disk differ")
    args = ap.parse_args()
    stale = []
    for rel, data in outputs().items():
        path = ASSETS / rel
        if args.check:
            if not path.is_file() or path.read_bytes() != data:
                stale.append(rel)
            continue
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        print(f"wrote {path.relative_to(HERE.parent)} ({len(data)} bytes)")
    if stale:
        print("out of date: " + ", ".join(stale), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
