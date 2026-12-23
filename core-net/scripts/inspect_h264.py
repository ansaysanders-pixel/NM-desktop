"""Report slice categories in a synthetic Annex-B stream without printing pixels."""
import pathlib
import re
import sys

data = pathlib.Path(sys.argv[1]).read_bytes()
markers = list(re.finditer(b"\x00\x00\x01", data))
counts = {}

def read_ue(bits, offset):
    zeros = 0
    while offset < len(bits) and bits[offset] == "0":
        zeros += 1; offset += 1
    if offset + zeros >= len(bits): raise ValueError("truncated Exp-Golomb code")
    value = int(bits[offset:offset + zeros + 1], 2) - 1
    return value, offset + zeros + 1

for index, marker in enumerate(markers):
    start = marker.end()
    end = markers[index + 1].start() if index + 1 < len(markers) else len(data)
    nal = data[start:end]
    if not nal or nal[0] & 31 not in (1, 5): continue
    rbsp = nal[1:].replace(b"\x00\x00\x03", b"\x00\x00")
    bits = "".join(f"{byte:08b}" for byte in rbsp[:32])
    try:
        _, offset = read_ue(bits, 0)
        slice_type, _ = read_ue(bits, offset)
        name = {0: "P", 1: "B", 2: "I", 3: "SP", 4: "SI"}[slice_type % 5]
        counts[name] = counts.get(name, 0) + 1
    except (ValueError, KeyError):
        counts["invalid"] = counts.get("invalid", 0) + 1
print(counts)
