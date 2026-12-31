"""Compare two players on the same Pi 5 in short or sustained Chopper 2 flights."""
import argparse
import json
from pathlib import Path
import re
import runpy
import shutil
import statistics
import time

from pi_telemetry import digest, measure, require

SHIPPED = runpy.run_path(str(Path(__file__).with_name("check-chopper2.py")))["SHA256"]
SECONDS = 900
PLAYERS = ("previous", "candidate")
CONTROLS = re.compile(r"controls ([\d.]+) Hz \((\d+) manual\), world ([\d.]+) Hz, "
                      r"rendering ([\d.]+) fps, SID (\d+) us/tick, (\d+) PCM frames missed")
FLIGHT = re.compile(r"flight: (\d+) solves, ([\d.]+) Hz, (\d+) us/solve, input sequence (\d+), (\d+) gaps")


def collect(folder, player, cart, label, seconds):
    require(digest(cart) == SHIPPED, "Expected the original Chopper 2 v0.2.2 cartridge")
    folder.mkdir(parents=True)
    meta = {"label": label, "player": digest(player), "cart": SHIPPED, "started": time.time(), "duration": seconds}
    (folder / "meta.json").write_text(json.dumps(meta, indent=2))
    print("Starting", folder, label, meta["player"], flush=True)
    cmd = [player, cart, "--fullscreen", "--seconds", str(seconds), "--data", folder / "data",
           "--report", folder / "report.json"]
    measure(cmd, folder, "flight.log", seconds + 120, interval=2)
    require(digest(player) == meta["player"] and digest(cart) == SHIPPED, "Files changed during flight")
    result = summary(folder, seconds)
    print(json.dumps({k: v for k, v in result.items() if k != "affected"}), flush=True)


def windows(log, seconds=SECONDS):
    # Both counters are cumulative. The first two 600-sample reports are warm-up.
    controls = CONTROLS.findall(log)
    flights = FLIGHT.findall(log)
    require(min(len(controls), len(flights)) >= seconds // 5 - 5, "Incomplete cartridge telemetry")
    require(abs(len(controls) - len(flights)) <= 1, "Mismatched telemetry")
    result = []
    for i in range(min(len(controls), len(flights))):
        rate, manual, world, fps, sid, pcm = controls[i]
        solves, hz, solve_us, sequence, gaps = flights[i]
        require(int(manual) == 0 and int(solves) == 600, "Unexpected flight mode or step count")
        if i < 2:
            continue
        gap_delta = int(gaps) - int(flights[i-1][-1])
        pcm_delta = int(pcm) - int(controls[i-1][-1])
        require(min(gap_delta, pcm_delta) >= 0 and
                int(sequence) - int(flights[i-1][-2]) == 600 + gap_delta, "Missing or reset counters")
        result.append(dict(window=i+1, controls=float(rate), world=float(world), rendering=float(fps),
                           flight=float(hz), gaps=gap_delta, missed_pcm=pcm_delta,
                           sid_us=int(sid), solve_us=int(solve_us)))
    return result


def summary(folder, seconds=SECONDS):
    meta = json.loads((folder / "meta.json").read_bytes())
    require(meta["cart"] == SHIPPED, "Wrong cartridge")
    require(meta.get("duration", SECONDS) == seconds, "Wrong flight duration")
    r = json.loads((folder / "report.json").read_bytes())
    require(r["end_reason"] == "seconds" and not r["errors"] and not r["undeclared_pipelines"]
            and not r["error"] and not r["exit_status"] and seconds - 15 <= r["seconds"] <= seconds + 1, "Incomplete flight")
    require(r["fullscreen"] and r["output"] == [1920, 1080] and 59 <= r["refresh_hz"] <= 61
            and r["startup"]["ranks"] == 4
            and r["presented"] and r["pictures_submitted"] == r["shared_pictures"] > 0,
            "Unexpected display, rank count or presentation path")
    log = (folder / "flight.log").read_text(errors="replace")
    # v0.2.1 reports underruns but predates the audio driver and frame fields.
    require("music: playing" in log and "tiles ASTC 4x4" in log, "Missing music or ASTC game data")
    if meta["label"] == "candidate":
        require(r["audio_frames"] > 0 and r["audio_driver"], "No active audio")
    rows = windows(log, seconds)
    samples = [json.loads(line) for line in (folder / "telemetry.jsonl").read_text().splitlines()]
    workers = [s["worker"] for s in samples if s.get("worker", {}).get("VmHWM")]
    require(len(workers) >= seconds // 3, "Incomplete worker telemetry")
    active = samples[-1]["cpu_ticks"] - samples[0]["cpu_ticks"]
    idle = samples[-1]["idle_ticks"] - samples[0]["idle_ticks"]
    values = {k: r[k] for k in ("driver", "picture", "refresh_hz", "seconds", "ready_ms",
                                "presented", "repeats", "shared_pictures", "startup_ms",
                                "fps", "interval_p95_us", "interval_p99_us", "interval_max_us",
                                "input_ticks", "input_missed", "input_interval_p95_us", "audio_underruns")}
    powers = sorted({s["throttled"] for s in samples if "throttled" in s})
    require(powers, "Missing throttling measurements")
    for key in ("audio_driver", "audio_frames", "audio_preroll_frames", "first_game_audio_ms",
                "first_audio_underrun_ms", "first_input_miss_ms", "input_interval_max_us"):
        values[key] = r.get(key)
    result = dict(**meta, **values, windows=len(rows),
                  cpu_percent=round(100*(1-idle/active), 2),
                  controls=statistics.mean(s["controls"] for s in rows),
                  rendering=statistics.mean(s["rendering"] for s in rows),
                  world=statistics.mean(s["world"] for s in rows),
                  flight=statistics.mean(s["flight"] for s in rows),
                  gaps=sum(s["gaps"] for s in rows), missed_pcm=sum(s["missed_pcm"] for s in rows),
                  gap_windows=sum(s["gaps"] > 0 for s in rows),
                  pcm_windows=sum(s["missed_pcm"] > 0 for s in rows),
                  affected=[s for s in rows if s["gaps"] or s["missed_pcm"]],
                  peak_player_kib=max(s.get("player", {}).get("VmHWM", 0) for s in samples),
                  peak_worker_kib=max(w["VmHWM"] for w in workers),
                  worker_swap_kib=max(w.get("VmSwap", 0) for w in workers),
                  available_min_kib=min(s["MemAvailable"] for s in samples),
                  max_temp_c=max(s["temperature"] for s in samples),
                  throttled=powers)
    (folder / "summary.json").write_text(json.dumps(result, indent=2))
    return result


def label_for(number):
    return PLAYERS[(number - 1) % 2]


def compare(out, first, seconds, count):
    records = [summary(out / f"{number}-{label_for(number)}", seconds)
               for number in range(first, first + count)]
    for key in ("driver", "picture", "refresh_hz"):
        require(all(r[key] == records[0][key] for r in records), f"Different {key}")
    for i, r in enumerate(records):
        require(r["label"] == label_for(first + i) and r["player"] == records[i % 2]["player"], "Unexpected player")
        if i:
            require(r["started"] >= records[i-1]["started"] + seconds - 1, "Overlapping or reordered flights")
    require(records[0]["player"] != records[1]["player"], "Identical players")
    require(len({r["audio_driver"] for r in records if r["audio_driver"]}) <= 1, "Different audio drivers")
    groups = {}
    for label in PLAYERS:
        runs = [r for r in records if r["label"] == label]
        totals = {k: sum(r[k] for r in runs) for k in
                  ("gaps", "missed_pcm", "gap_windows", "pcm_windows", "input_missed", "audio_underruns", "windows")}
        means = {k: statistics.mean(r[k] for r in runs) for k in
                 ("fps", "controls", "world", "flight", "rendering", "interval_p95_us", "interval_p99_us")}
        groups[label] = dict(**totals, **means)
    previous, candidate = groups["previous"], groups["candidate"]
    review = [k for k in ("gaps", "missed_pcm", "input_missed", "audio_underruns",
                          "interval_p95_us", "interval_p99_us") if candidate[k] > previous[k]]
    review += [k for k in ("fps", "controls", "world", "flight", "rendering") if candidate[k] < previous[k]]
    if any(r["throttled"] != [0] for r in records):
        review.append("power or thermal throttling")
    report = dict(first_run=first, seconds_per_run=seconds, smoke=count == 2, groups=groups, review=review)
    (out / "comparison.json").write_text(json.dumps(dict(runs=records, **report), indent=2))
    print(json.dumps(report, indent=2))
    print("Review all recurring losses and check picture and sound before release.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--player", type=Path)
    parser.add_argument("--cart", type=Path)
    parser.add_argument("--quick", action="store_true", help="one three-minute flight per player for smoke testing")
    runs = parser.add_mutually_exclusive_group()
    runs.add_argument("--run", type=int, help="collect one flight, odd for previous or even for candidate")
    runs.add_argument("--first-run", type=int, default=1, help="first of the consecutive flights to compare")
    args = parser.parse_args()
    seconds, count = (180, 2) if args.quick else (SECONDS, 4)
    if args.first_run < 1 or (args.run is not None and (args.run < 1 or not args.cart)):
        parser.error("Use positive run numbers and provide --cart for collection")
    if args.cart:
        if not args.previous or not args.player or not shutil.which("vcgencmd"):
            parser.error("Collection needs both players and vcgencmd on the Pi")
        numbers = [args.run] if args.run else range(args.first_run, args.first_run + count)
        for i in numbers:
            label = label_for(i)
            player = args.previous if label == "previous" else args.player
            collect(args.out / f"{i}-{label}", player.resolve(), args.cart.resolve(), label, seconds)
        if args.run:
            return
    compare(args.out, args.first_run, seconds, count)


if __name__ == "__main__":
    main()
