"""Run the production Windows encoder, network and viewer with a moving 1080p test source."""

import argparse
import os
from pathlib import Path
from queue import Empty, Queue
import re
import secrets
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
import time


COUNTERS = re.compile(r"Viewer counters: ms=(\d+) decoded=(\d+) drawn=(\d+) d3d11=([01])")
ROOT = Path(__file__).resolve().parents[2]


def collect(stream, queue):
    for line in stream:
        queue.put(line.strip())


def start(helper, mode, code, environment, *args):
    process = subprocess.Popen(
        [str(helper), mode, *map(str, args)],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        encoding="utf-8", errors="replace", creationflags=subprocess.CREATE_NO_WINDOW, env=environment,
    )
    queue = Queue()
    Thread(target=collect, args=(process.stdout, queue), daemon=True).start()
    process.stdin.write(code + "\n")
    process.stdin.close()
    return process, queue


def stop(process):
    if process.poll() is None:
        process.terminate()
    process.wait(timeout=5)
    process.stdout.close()


def next_line(lines, deadline):
    try:
        return lines.get(timeout=max(deadline - time.monotonic(), 0))
    except Empty:
        raise RuntimeError("timed out waiting for the performance counters") from None


def measure(helper, fps, seconds, minimum, desktop_probe):
    environment = {**os.environ, "NMDESK_PERF_LOG": "1"}
    code = secrets.token_hex(12)
    scratch = (ROOT / ".toolchains").resolve()
    if not scratch.is_relative_to(ROOT):
        raise RuntimeError("test staging directory must be inside the workspace")
    scratch.mkdir(exist_ok=True)
    with TemporaryDirectory(prefix="nm-fps-", dir=scratch) as directory:
        folder = Path(directory)
        host, host_lines = start(helper, "bench-host", code, environment, folder / "host.bin", fps)
        try:
            deadline = time.monotonic() + 30
            while True:
                line = next_line(host_lines, deadline)
                if line.startswith("Ticket: "):
                    ticket = line.removeprefix("Ticket: ")
                    break
                if line.startswith("Error:"):
                    raise RuntimeError(line)
            viewer, viewer_lines = start(helper, "watch", code, environment, folder / "viewer.bin", ticket)
            desktop = None
            try:
                deadline = time.monotonic() + seconds + 40
                samples = []
                second_rates = []
                full_hd = False
                reliable = False
                while True:
                    line = next_line(viewer_lines, deadline)
                    if line == "Video format: 1920x1080":
                        full_hd = True
                    if line == "Video transport: reliable":
                        reliable = True
                    if line.startswith("Error:"):
                        raise RuntimeError(line)
                    if line.startswith("Network counters:"):
                        print(line)
                    match = COUNTERS.fullmatch(line)
                    if not match:
                        continue
                    sample = tuple(map(int, match.groups()))
                    ms, decoded, drawn, gpu = sample
                    if ms < 2000:
                        continue  # First keyframe, decoder start and connection warm-up.
                    if samples:
                        old_ms, old_decoded, old_drawn, _ = samples[-1]
                        rate = 1000 / (ms - old_ms)
                        drawn_fps = (drawn - old_drawn) * rate
                        second_rates.append(drawn_fps)
                        print(f"Viewer: decode={(decoded-old_decoded)*rate:.1f} fps draw={drawn_fps:.1f} fps GPU={gpu}")
                    samples.append(sample)
                    if desktop_probe and desktop is None:
                        # The active viewer provides visible motion for the normal DXGI capture path.
                        desktop = subprocess.Popen([str(desktop_probe)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                                   text=True, encoding="utf-8", creationflags=subprocess.CREATE_NO_WINDOW)
                    if samples[-1][0] - samples[0][0] >= seconds * 1000:
                        break
                if not full_hd:
                    raise RuntimeError("benchmark did not negotiate 1920x1080")
                if not reliable:
                    raise RuntimeError("benchmark did not negotiate reliable video")
                while not host_lines.empty():
                    line = host_lines.get_nowait()
                    if line.startswith(("Capture counters:", "Sender counters:", "Adaptive video:")):
                        print(line)
                elapsed = (samples[-1][0] - samples[0][0]) / 1000
                decoded_fps = (samples[-1][1] - samples[0][1]) / elapsed
                drawn_fps = (samples[-1][2] - samples[0][2]) / elapsed
                print(f"1080p, {elapsed:.2f}s: decode {decoded_fps:.2f} fps, draw {drawn_fps:.2f} fps "
                      f"(lowest one-second sample {min(second_rates):.2f} fps)")
                if desktop is not None:
                    output, _ = desktop.communicate(timeout=15)
                    print(f"Normal DXGI capture test:\n{output.strip()}")
                    if desktop.returncode:
                        raise RuntimeError("desktop capture probe failed")
                if not all(item[3] for item in samples):
                    raise RuntimeError("GPU decode/render did not stay enabled")
                if min(second_rates) < minimum:
                    raise RuntimeError(f"one-second draw throughput below {minimum:g} fps")
            finally:
                if desktop is not None:
                    stop(desktop)
                stop(viewer)
        finally:
            stop(host)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--helper", type=Path, default=ROOT / "core-net" / "target" / "release" / "session.exe")
    parser.add_argument("--fps", type=int, choices=range(60, 121), metavar="60–120", default=90)
    parser.add_argument("--seconds", type=int, default=10)
    parser.add_argument("--minimum", type=float, default=60)
    parser.add_argument("--desktop-probe", type=Path)
    arguments = parser.parse_args()
    if arguments.seconds < 5 or arguments.minimum <= 0:
        parser.error("measure at least five seconds with a positive target")
    measure(arguments.helper, arguments.fps, arguments.seconds, arguments.minimum, arguments.desktop_probe)
