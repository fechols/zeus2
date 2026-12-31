"""Pack small JavaScript cartridges on the host and measure them serially on a Pi 5."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

from pi_telemetry import digest, measure, require

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.getenv("ZEUS_BIN", ROOT / "target/checks"))
# Name, rank count, 16 MiB ordinary JS arrays per rank.
CASES = [
    ("idle", 1, 0),
    ("idle4", 4, 0),
    ("four128", 4, 8),
    ("two256", 2, 16),
    ("one640", 1, 40),
    ("overbudget", 1, None),
    ("restart", 1, 0),
]


def pack(out, cart):
    out.mkdir(parents=True, exist_ok=True)
    tests = ROOT / "tests/js"
    with tempfile.TemporaryDirectory() as temp:
        source = Path(temp)
        for name, ranks, blocks in CASES:
            if name == "restart":
                continue  # Reopen the exact original idle cartridge after the refusal.
            if blocks is None:
                script = (tests / "over-budget.js").read_text(encoding="utf-8")
            else:
                script = f"globalThis.heapTest = {{count: {blocks}, holdMs: 1500}};\n"
                script += (tests / "heap.js").read_text(encoding="utf-8")
            manifest = dict(version=3, kind="js", id=f"org.zeus.memory.{name}", title=name,
                            age=0, entry="main.js", turbo=ranks > 1)
            (source / "main.js").write_text(script, encoding="utf-8")
            (source / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
            subprocess.run([cart, "pack", source, "-o", out / (name + ".zcart")], check=True)


def run(player, games, out):
    results = []
    binary = digest(player)
    for name, ranks, blocks in CASES:
        cart = games / (("idle" if name == "restart" else name) + ".zcart")
        folder = out / name
        folder.mkdir(parents=True)
        report = folder / "report.json"
        command = [player, cart, "--headless", "--seconds", "35", "--timeout", "30",
                   "--ranks", str(ranks), "--report", report, "--data", out / "data"]
        measure(command, folder, "player.log", 60, interval=0.1)
        r = json.loads(report.read_bytes())
        require(r["sha256"] == digest(cart) and r["end_reason"] == "game_exit"
                and not r["errors"] and not r["exit_status"] and not r["error"]
                and r["startup"]["ranks"] == ranks, f"{name} failed, see {report}")
        markers = (["Budget rejection and recovery OK"] if blocks is None else
                   [f"JS heap OK {i}" for i in range(ranks)])
        require(all(m in r["log"] for m in markers), f"{name} missing success marker")
        samples = [json.loads(line) for line in (folder / "telemetry.jsonl").read_text().splitlines()]
        workers = [s["worker"] for s in samples if s.get("worker", {}).get("VmRSS")]
        require(len(workers) >= 5, f"{name} has too few samples")
        item = dict(name=name, ranks=ranks, mib_per_rank=None if blocks is None else blocks * 16,
                    cartridge=r["sha256"], budget=r["startup"]["ram_budget_bytes"],
                    ready_ms=r["ready_ms"], elapsed_ms=r["elapsed_ms"],
                    peak_worker_kib=max(w["VmHWM"] for w in workers),
                    peak_player_kib=max(s.get("player", {}).get("VmHWM", 0) for s in samples),
                    worker_swap_kib=max(w.get("VmSwap", 0) for w in workers),
                    available_min_kib=min(s["MemAvailable"] for s in samples),
                    max_temp_c=max(s["temperature"] for s in samples),
                    throttled=sorted({s["throttled"] for s in samples if "throttled" in s}))
        results.append(item)
        print(json.dumps(item), flush=True)
        (out / "memory.json").write_text(json.dumps(dict(player=binary, results=results), indent=2))
    require(digest(player) == binary, "Player changed between runs")
    require(results[0]["cartridge"] == results[-1]["cartridge"], "Wrong recovery cartridge")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    host = commands.add_parser("pack")
    host.add_argument("games", type=Path)
    host.add_argument("--cart", type=Path, default=BIN / "zeus-cart")
    pi = commands.add_parser("run")
    pi.add_argument("games", type=Path)
    pi.add_argument("--player", type=Path, required=True)
    pi.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.command == "pack":
        pack(args.games, args.cart)
    else:
        run(args.player.resolve(), args.games, args.out)


if __name__ == "__main__":
    main()
