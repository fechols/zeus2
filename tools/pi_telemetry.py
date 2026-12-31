"""Record process and system memory on the Pi without adding a profiler to the game."""
import hashlib
import json
from pathlib import Path
import subprocess
import time


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as stream:
        h = hashlib.sha256()
        for block in iter(lambda: stream.read(1 << 20), b""):
            h.update(block)
        return h.hexdigest()


def fields(path, keys):
    result = {}
    for line in path.read_text().splitlines():
        name, _, value = line.partition(":")
        if name in keys:
            result[name] = int(value.split()[0])
    return result


def sample(pid, elapsed, power):
    # Report the player and its worker separately. Shared pages can appear in both.
    parent = Path("/proc") / str(pid)
    snapshot = {"elapsed": round(elapsed, 3),
                **fields(Path("/proc/meminfo"), ("MemAvailable", "SwapFree"))}
    cpu = list(map(int, Path("/proc/stat").read_text().splitlines()[0].split()[1:9]))
    snapshot.update(cpu_ticks=sum(cpu), idle_ticks=cpu[3])
    snapshot["temperature"] = int(Path("/sys/class/thermal/thermal_zone0/temp").read_text()) / 1000
    if power:
        status = subprocess.run(["vcgencmd", "get_throttled"], capture_output=True, text=True, timeout=3)
        require(status.returncode == 0, "Cannot read throttling state")
        snapshot["throttled"] = int(status.stdout.strip().split("=")[-1], 16)
    try:
        snapshot["player"] = fields(parent / "status", ("VmRSS", "VmSwap", "VmHWM"))
        for task in (parent / "task").iterdir():
            for child in (task / "children").read_text().split():
                proc = Path("/proc") / child
                if b"--zeus-worker" in (proc / "cmdline").read_bytes():
                    snapshot["worker"] = fields(proc / "status", ("VmRSS", "VmSwap", "VmHWM"))
                    return snapshot
    except (FileNotFoundError, ProcessLookupError):
        pass  # A process or thread can exit during a sample.
    return snapshot


def measure(cmd, folder, log_name, timeout, interval):
    log_path = folder / log_name
    with log_path.open("wb") as log, (folder / "telemetry.jsonl").open("w") as stream:
        start = time.monotonic()
        with subprocess.Popen(cmd, stderr=log, stdout=subprocess.DEVNULL) as process:
            try:
                index = 0
                while process.poll() is None:
                    elapsed = time.monotonic() - start
                    require(elapsed < timeout, f"Timeout, see {log_path}")
                    entry = sample(process.pid, elapsed, index % round(10 / interval) == 0)
                    print(json.dumps(entry), file=stream, flush=True)
                    index += 1
                    try:
                        process.wait(timeout=interval)
                    except subprocess.TimeoutExpired:
                        pass
            finally:
                if process.poll() is None:
                    process.terminate()
                    try:
                        process.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        process.kill()
            require(process.returncode == 0, f"Player failed, see {log_path}")
