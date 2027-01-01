"""Exercise the launcher, protocol, recording format and movie SDK on real cartridges."""
import argparse
import base64
from contextlib import contextmanager
import json
import os
from pathlib import Path
import platform
import shutil
import socket
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get("ZEUS_BIN", ROOT / "target/checks")).resolve()
SOURCE = ROOT / "tests/developer"


def run(*args):
    result = subprocess.run(args, cwd=ROOT, timeout=90, capture_output=True)
    if result.returncode:
        raise RuntimeError(f"{args} failed ({result.returncode})\n"
                           + result.stderr.decode(errors="replace") + result.stdout.decode(errors="replace"))
    return result.stdout


def pack(tmp, name, kind):
    game = tmp / name
    manifest = dict(version=3, id="org.zeus.test." + name, title=name, age=0,
                    entry="main.js" if kind == "js" else "main.wasm", kind=kind)
    (game / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    cart = tmp / (name + ".zcart")
    run(BIN / "zeus-cart", "pack", game, "-o", cart)
    return [BIN / "zeus2", cart, "--headless", "--data", tmp / "data"]


def movies(tmp, native):
    g = tmp / "movie"
    g.mkdir()
    (tmp / "text.srt").write_text("1\n00:00:00,100 --> 00:00:00,800\nZeus\n\n", encoding="utf-8")
    ffmpeg = ["ffmpeg", "-v", "error", "-nostdin", "-f", "lavfi", "-i"]
    run(*ffmpeg, "testsrc2=duration=1:size=320x192:rate=12", "-c:v", "ffv1", tmp / "source.mkv")
    for suffix, codec in [("flac", "flac"), ("ogg", "libvorbis"), ("opus", "libopus")]:
        duration = "0.45" if suffix == "ogg" else "1"
        run(*ffmpeg, "sine=frequency=600:duration=" + duration, "-c:a", codec, g / ("tone." + suffix))
    for asset in ["movie.mkv", "movie.webm"]:
        (g / "main.js").write_bytes((SOURCE / "movie.js").read_bytes().replace(b"movie.mkv", asset.encode()))
        run(BIN / "zeus-cart", "film", tmp / "source.mkv", "-o", g / asset,
            "--audio", "en=" + str(g / "tone.flac"), "--audio", "es=" + str(g / "tone.ogg"),
            "--subtitles", "en=" + str(tmp / "text.srt"))
        report = json.loads(run(*pack(tmp, "movie", "js"), "--seconds", "8"))
        assert "movie passed" in report["log"] and report["audio_peak"] > 0, report

    if native:
        sdk = BIN / "sdk" if (BIN / "sdk/build.sh").is_file() else ROOT / "sdk"
        game = tmp / "game"
        game.mkdir()
        shutil.copyfile(g / "movie.mkv", game / "movie.mkv")
        default = Path(os.environ["ProgramFiles"]) / "Git/bin/bash.exe" if os.name == "nt" else "sh"
        shell = os.getenv("BASH_EXE", default)
        run(shell, (sdk / "build.sh").as_posix(), "--debug", "-o", (game / "main.wasm").as_posix(),
            (SOURCE / "movie.c").as_posix())
        play = pack(tmp, "game", os.environ.get("ZEUS_TARGET", "wasm32"))
        assert (tmp / "game.debug.wasm").is_file()
        symbols = tmp / "game.debug.wasm"
        original = symbols.read_bytes()
        clash = subprocess.run([*play, "--profile", "--frame-log", symbols], capture_output=True, timeout=15)
        assert clash.returncode and b"conflicting output" in clash.stderr
        assert symbols.read_bytes() == original
        # A symbolized profile can push the game's last message out of the
        # report's 2 KiB log tail. Check the launcher's full console stream.
        movie = subprocess.run([*play, "--seconds", "8", "--profile"], cwd=ROOT,
                               capture_output=True, timeout=90, check=True)
        report = json.loads(movie.stdout)
        assert b"Native movie passed" in movie.stderr, movie.stderr.decode(errors="replace")
        assert report["end_reason"] == "game_exit" and not report["errors"] and report["audio_peak"] > 0, report


def recording(tmp):
    game = tmp / "capture"
    game.mkdir()
    (game / "main.js").write_text("""
        const turns = [];
        function frame(t) {
            turns.push([t,navigator.getGamepads()[0]?.buttons[0].pressed]);
            if (turns.length === 90) {console.log(JSON.stringify(turns)); Zeus.exit();}
            else requestAnimationFrame(frame);
        }
        requestAnimationFrame(frame);
    """, encoding="utf-8")
    play = pack(tmp, "capture", "js")
    recording = tmp / "session.zinput"
    log = tmp / "frames.jsonl"
    first = json.loads(run(*play, "--frames", "90", "--input", "2:a,7:", "--fixed-step", "16",
                           "--record", recording, "--frame-log", log, "--profile-out", tmp / "profile.json"))
    # Reject an aliased output before opening it and truncating the capture.
    clash = subprocess.run([*play, "--replay", recording, "--frame-log", recording],
                           timeout=15, capture_output=True)
    assert clash.returncode and b"conflicting output" in clash.stderr
    alias = tmp / "linked.zinput"
    os.link(recording, alias)
    clash = subprocess.run([*play, "--replay", recording, "--profile-out", alias],
                           timeout=15, capture_output=True)
    assert clash.returncode and b"conflicting output" in clash.stderr
    failure = subprocess.run([*play, "--frames", "1", "--profile-out", tmp / "missing/trace.json"],
                             timeout=30, capture_output=True)
    assert failure.returncode and b"saving profile" in failure.stdout + failure.stderr, failure
    second = json.loads(run(*play, "--replay", recording))
    assert first["frames"] == second["frames"] == 90 and first["input_ticks"] == second["input_ticks"]
    assert first["log"].splitlines()[0] == second["log"].splitlines()[0]
    assert "profiles" in json.loads((tmp / "profile.json").read_text())
    assert all("gpu_us" in json.loads(line) for line in log.read_text().splitlines())


def save_replay(tmp):
    game = tmp / "progress"
    game.mkdir()
    (game / "main.js").write_text("""
        async function increment() {
            let old = 0;
            if ((await Zeus.saves.estimate()).usage)
                old = Number(new TextDecoder().decode(await Zeus.saves.read("level")));
            await Zeus.saves.write("level", String(old + 1));
            console.log("progress " + old + " to " + (old + 1));
        }
        increment().catch(e => console.error(e.stack));
    """, encoding="utf-8")
    play = pack(tmp, "progress", "js")
    empty, seeded = tmp / "empty.zinput", tmp / "seeded.zinput"

    def check(before, *flags):
        report = json.loads(run(*play, "--frames", "120", *flags))
        assert f"progress {before} to {before + 1}" in report["log"], report

    check(0)
    check(1, "--record", empty)
    check(2, "--record", seeded, "--record-saves")
    check(3)
    check(0, "--replay", empty)
    check(2, "--replay", seeded)
    check(4)  # neither replay read or replaced current progress


def inspector(tmp):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = str(probe.getsockname()[1])
    play = [BIN / "zeus2", tmp / "capture.zcart", "--data", tmp / "data", "--headless",
            "--seconds", "0.4", "--inspect-brk", port]
    with subprocess.Popen(play, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as player:
        try:
            assert ("listening on 127.0.0.1:" + port) in player.stderr.readline().decode()
            subprocess.run(["node", SOURCE / "inspect.mjs", port], timeout=20, check=True)
            out, err = player.communicate(timeout=12)
            assert not player.returncode, (out, err)
            report = json.loads(out)
            assert report["frames"] == 90 and report["end_reason"] == "game_exit", report
            assert report["play_ms"] < 400, report
        finally:
            if player.poll() is None:
                player.kill()


@contextmanager
def dap(port):
    with socket.create_connection(("127.0.0.1", port), timeout=12) as client, client.makefile("rb") as wire:
        def receive():
            n = int(wire.readline().split(b":")[-1])
            assert wire.readline() == b"\r\n"
            return json.loads(wire.read(n))

        seq = 0
        def request(command, **args):
            nonlocal seq
            seq += 1
            msg = json.dumps(dict(type="request", seq=seq, command=command, arguments=args)).encode()
            client.sendall(b"Content-Length: %d\r\n\r\n" % len(msg) + msg)
            while True:
                reply = receive()
                if reply.get("request_seq") == seq:
                    assert reply["success"], reply
                    return reply["body"]

        yield request, receive


def pause_menu(tmp, cart):
    # Stop a running cartridge before the menu opens. Keep it stopped until
    # the menu closes, so the two pause intervals overlap on the game clock.
    env = dict(os.environ, SDL_VIDEO_DRIVER="dummy", SDL_RENDER_DRIVER="software", SDL_AUDIO_DRIVER="dummy")
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    play = [BIN / "zeus2", cart, "--data", tmp / "pause-data"]
    log, recording = tmp / "overlap.jsonl", tmp / "overlap.zinput"
    report = tmp / "pause.json"
    args = [*play, "--seconds", "3", "--dap", str(port), "--frame-log", log,
            "--record", recording, "--report", report,
            "--shell-script", "wait:2400 pause wait:750 pause wait:12000"]
    with subprocess.Popen(args, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as player:
        try:
            address = ("listening on 127.0.0.1:" + str(port)).encode()
            assert any(address in line for line in player.stderr)
            time.sleep(1.6)
            assert log.stat().st_size, "game must be running before the debugger attaches"
            with dap(port) as (request, receive):
                request("initialize")
                request("attach")
                request("configurationDone")
                assert receive()["event"] == "stopped"
                time.sleep(2.25)
                request("disconnect")
            out, err = player.communicate(timeout=15)
            assert player.returncode == 0, (out, err)
        finally:
            if player.poll() is None:
                player.kill()
    assert json.loads(report.read_text(encoding="utf-8"))["end_reason"] == "seconds"
    turns = [json.loads(line)["time_ms"] for line in log.read_text().splitlines()]
    assert len(turns) > 1 and turns == sorted(turns), "time regressed across overlapping pauses"
    replay = json.loads(run(*play, "--headless", "--replay", recording))
    assert replay["end_reason"] == "replay_end" and not replay["errors"], replay


def high_memory(tmp):
    host = {"Windows":"windows", "Linux":"linux", "Darwin":"macos"}[platform.system()]
    arch = "arm64" if platform.machine().lower() in ("arm64","aarch64") else "x86_64"
    wasi = Path(os.getenv("WASI_SDK", Path.home() / "opt" / f"wasi-sdk-35.0-{arch}-{host}"))
    game = tmp / "high"
    game.mkdir()
    flags = "-Wl,--no-entry,--export=main,--import-memory,--shared-memory,--max-memory=17179869184"
    src = SOURCE / "high.c"
    line = next(i for i, s in enumerate(src.read_text().splitlines(), 1) if "source breakpoint" in s)
    run(wasi / "bin/clang", "--target=wasm64", "-nostdlib", "-matomics", "-mbulk-memory",
        "-O0", "-g", flags, src, "-o", game / "main.wasm")
    with socket.socket() as probe:
        probe.bind(("127.0.0.1",0))
        port = probe.getsockname()[1]
    with subprocess.Popen([*pack(tmp, "high", "wasm64"), "--dap", str(port), "--dap-wait"],
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as player:
        try:
            assert "listening on 127.0.0.1" in player.stderr.readline().decode()
            with dap(port) as (request, receive):
                request("initialize")
                request("attach")
                request("setBreakpoints", source={"path":str(src)}, breakpoints=[dict(line=line)])
                request("configurationDone")
                assert receive()["body"]["reason"] == "entry"
                request("continue", threadId=1)
                assert receive()["body"]["reason"] == "breakpoint"
                assert request("stackTrace",threadId=1)["stackFrames"][0]["line"] == line
                address = "1:0x100000008"
                def read():
                    return base64.b64decode(request("readMemory",memoryReference=address,count=4)["data"])
                assert read() == bytes.fromhex("78563412")
                request("writeMemory", memoryReference=address, data="AAAAAA==")
                request("setDataBreakpoints", breakpoints=[dict(dataId="0x100000008",accessType="write")])
                request("continue", threadId=1)
                assert receive()["body"]["reason"] == "data breakpoint" and read() == bytes.fromhex("01000000")
                request("disconnect")
            out, err = player.communicate(timeout=10)
            assert player.returncode == 0, (out, err)
        finally:
            if player.poll() is None:
                player.kill()


def editor(tmp, vscode):
    # Give the test its own profile and a private workspace. No changes to
    # installed extensions or user settings. Use the editor binary directly.
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    player = BIN / ("zeus2.exe" if os.name == "nt" else "zeus2")
    env = dict(os.environ, ZEUS_TEST_DIR=str(tmp), ZEUS_TEST_PORT=str(port), ZEUS_PLAYER=str(player))
    env.pop("ELECTRON_RUN_AS_NODE", None)
    opts = {}
    if os.name == "nt":
        info = subprocess.STARTUPINFO()
        info.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        info.wShowWindow = subprocess.SW_HIDE
        opts["startupinfo"] = info
    subprocess.run([vscode, "--disable-extensions", "--disable-gpu", "--skip-welcome",
                    "--skip-release-notes", "--wait", "--user-data-dir=" + str(tmp / "editor"),
                    "--extensions-dir=" + str(tmp / "extensions"),
                    "--extensionDevelopmentPath=" + str(ROOT / "sdk/debug"),
                    "--extensionTestsPath=" + str(SOURCE / "editor.js")],
                   env=env, timeout=90, check=True, **opts)
    assert (tmp / "editor-passed").read_text() == "ok"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wide", action="store_true", help="also commit more than 4 GiB in a debugger target")
    parser.add_argument("--vscode", type=Path, help="also run the wide test in the given VS Code executable")
    parser.add_argument("--native", action="store_true", help="also build a C movie with WASI SDK 35")
    parser.add_argument("--inspector", action="store_true", help="exercise DevTools with Node.js 22 or newer")
    parser.add_argument("--pause-cart", type=Path, help="test debugger and menu overlap with a running Spin cartridge")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as folder:
        where = Path(folder)
        recording(where)
        save_replay(where)
        if args.inspector:
            inspector(where)
        movies(where, args.native)
        if args.wide or args.vscode:
            high_memory(where)
        if args.vscode:
            editor(where, args.vscode)
        if args.pause_cart:
            pause_menu(where, args.pause_cart.resolve())
    print("Developer checks passed")
