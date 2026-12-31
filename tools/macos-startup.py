"""Measure Chopper 2 in fresh signed processes without reading or clearing OS caches."""
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile

from checked_zstd import read_json

out = Path("target/macos")
player = Path("target/release/zeus2")
game = Path((out / "last-game").read_text().strip()) / "build-zeus2/chopper2.zcart"
dest = Path(tempfile.mkdtemp(prefix="startup.", dir=out))
print("Reports and stderr in", dest, flush=True)
rows = []
for i in range(1, 6):
    path = dest / f"{i}.json"
    with path.with_suffix(".log").open("wb") as log:
        subprocess.run([player, game, "--data", dest / "data", "--seconds", "3.4",
                        "--report", path], check=True, timeout=60, stderr=log, stdout=subprocess.DEVNULL)
    report = json.loads(path.read_bytes())
    stages = report["startup"]
    if (report["error"] or not report["startup_ms"] or report["undeclared_pipelines"]
            or not 0 < report["shared_pictures"] == report["pictures_submitted"]):
        raise SystemExit(f"No valid shared picture or unexpected pipeline in {path}")
    profile = read_json(dest / "data/library.json.zst")
    snapshot, verification = profile["launches"][-1]["ms"][:2]
    rows.append(dict(open_ms=snapshot + verification, **{
        stage + "_ms": stages[stage + "_us"] / 1000
        for stage in ("compile", "device", "shaders", "pipelines")
    }, ready_ms=report["ready_ms"], game_ms=report["startup_ms"] - report["ready_ms"],
        first_ms=report["startup_ms"], including_open_ms=snapshot + verification + report["startup_ms"]))
    print(i, rows[-1], flush=True)
summary = {k: median(row[k] for row in rows) for k in rows[0]}
print("Medians", summary)
(dest / "summary.json").write_text(json.dumps({"runs": rows, "median": summary}, indent=2))
