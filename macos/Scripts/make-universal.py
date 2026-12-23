#!/usr/bin/env python3
"""Combine thin Mach-O static archives into a universal (fat) libNMCore.a.

Works on any host, including Windows, so the macOS network core can be built
offline without Xcode. On macOS `lipo -create` may be used instead.
"""
import argparse
import struct
import sys
from pathlib import Path

FAT_MAGIC = 0xCAFEBABE
# <cpu_type, cpu_subtype, alignment exponent> as defined in <mach/machine.h>
ARCHES = [
    ("arm64", 0x0100000C, 0, 14),
    ("x86_64", 0x01000007, 3, 14),
]


def build(arm64: Path, x86_64: Path, output: Path) -> None:
    slices = []
    for (name, cputype, cpusubtype, align), path in zip(ARCHES, [arm64, x86_64]):
        data = path.read_bytes()
        if len(data) < 8:
            raise SystemExit(f"{path} is too small to be a Mach-O archive")
        magic = struct.unpack(">I", data[:4])[0]
        if magic == FAT_MAGIC:
            raise SystemExit(f"{path} is already a universal binary; supply a thin slice")
        # Static archives produced by llvm-ar start with "!<arch>\n".
        if not data.startswith(b"!<arch>\n"):
            raise SystemExit(f"{path} is not a static archive")
        slices.append((cputype, cpusubtype, align, data))

    header_size = 8 + 20 * len(slices)
    offset = header_size
    records = []
    for cputype, cpusubtype, align, data in slices:
        alignment = 1 << align
        offset = (offset + alignment - 1) // alignment * alignment
        records.append((cputype, cpusubtype, offset, len(data), align))
        offset += len(data)

    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("wb") as file:
        file.write(struct.pack(">II", FAT_MAGIC, len(slices)))
        for record in records:
            file.write(struct.pack(">iiIII", *record))
        for record, (_, _, _, data) in zip(records, slices):
            file.write(b"\0" * (record[2] - file.tell()))
            file.write(data)
    print(f"universal {output} ({offset:,} bytes, {', '.join(a[0] for a in ARCHES)})")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("arm64", type=Path)
    parser.add_argument("x86_64", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.arm64, args.x86_64, args.output)
