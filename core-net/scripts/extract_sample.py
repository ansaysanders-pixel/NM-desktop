"""Extract Annex-B frames from the SDK emulator's bundled sample video."""
import json
import pathlib
import subprocess

root = pathlib.Path(__file__).resolve().parents[2]
probe = pathlib.Path(r"C:\Program Files\Tencent\QQBrowser\22.5.7007.400\ffmpeg\ffprobe.exe")
source = root / ".toolchains/android/emulator/resources/default.mp4"
target = root / ".toolchains/tmp/sample-frames.bin"
data = json.loads(subprocess.check_output([
    str(probe), "-v", "error", "-select_streams", "v:0", "-read_intervals", "%+#30",
    "-show_entries", "stream=extradata:packet=data", "-show_data", "-of", "json", str(source),
], text=True))

def decode_dump(dump):
    return bytes.fromhex("".join(line.split(":", 1)[1].split("  ", 1)[0] for line in dump.splitlines() if ":" in line))

config = decode_dump(data["streams"][0]["extradata"])
assert config[0] == 1
prefix_length = (config[4] & 3) + 1
offset = 6
output = bytearray()
for group_count in (config[5] & 31,):
    for _ in range(group_count):
        size = int.from_bytes(config[offset:offset + 2], "big"); offset += 2
        output += b"\0\0\0\1" + config[offset:offset + size]; offset += size
pps_count = config[offset]; offset += 1
for _ in range(pps_count):
    size = int.from_bytes(config[offset:offset + 2], "big"); offset += 2
    output += b"\0\0\0\1" + config[offset:offset + size]; offset += size
config_annexb = bytes(output)
records = bytearray()
for number, packet_data in enumerate(data["packets"]):
    packet = decode_dump(packet_data["data"])
    frame = bytearray(config_annexb if number == 0 else b"")
    offset = 0
    while offset < len(packet):
        size = int.from_bytes(packet[offset:offset + prefix_length], "big"); offset += prefix_length
        if size <= 0 or offset + size > len(packet): raise ValueError("invalid AVC packet")
        frame += b"\0\0\0\1" + packet[offset:offset + size]; offset += size
    records += len(frame).to_bytes(4, "little") + frame
target.write_bytes(records)
print(f"Extracted {len(data['packets'])} Annex-B frames")
