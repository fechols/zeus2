"""Exercise ordinary threads and Turbo ranks at both guest pointer widths."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
bin_dir = Path(os.getenv("ZEUS_BIN", root / "target/checks")).resolve()
player = Path(os.getenv("ZEUS_PLAYER", bin_dir / "zeus2")).resolve()
bash = os.getenv("BASH_EXE", "bash")
if os.name == "nt" and "BASH_EXE" not in os.environ:
    bash = str(Path(os.environ["ProgramFiles"]) / "Git/bin/bash.exe")

C = r"""
#include <pthread.h>
#include <stdint.h>
#include <zeus_three.h>
#include <web.h>
#include <turbo.h>
#ifdef __cplusplus
#include <vector>
#endif
static void *thread(void *p) {
    *(int*)p += 2;
    return p;
}
int main(void) {
    if (sizeof(void *) != WIDTH) return 1;
    if (sizeof(ZeusThreeProperties) != (WIDTH == 8 ? 160 : 136)) return 4;
    ZeusThree node = zeusThreeCreate(ZEUS_THREE_GROUP);
    ZeusThreeProperties props;
    if (!node || !zeusThreeGet(node, &props)) return 5;
    props.position[0] = 7.5f;
    props.params[7] = 13.5f;
    if (!zeusThreeUpdate(&props, 1)) return 6;
    props.position[0] = props.params[7] = 0;
    if (!zeusThreeGet(node, &props) || props.position[0] != 7.5f || props.params[7] != 13.5f) return 7;
    zeusThreeRelease(node);
#ifdef __cplusplus
    std::vector<int> v{40};
    int &x = v[0];
#else
    int x = 40;
#endif
    if (turboCount() > 1) {
        if (turboRank() == 0) {
            if (turboSend(1,7,&x,4)) return 2;
        } else {
            x = 0;
            if (turboRecv(0,7,&x,4,NULL) || x != 40) return 3;
        }
        if (turboBarrier()) return 4;
    } else {
        pthread_t tid;
        void *result = NULL;
        if (pthread_create(&tid,NULL,thread,&x) || pthread_join(tid,&result)
            || result != &x || x != 42) return 5;
    }
    consoleLog("native OK");
    // A Turbo rank retires by returning. Closing the whole game here can
    // interrupt another rank that is still returning from the barrier.
    if (turboCount() == 1) windowClose();
    return 0;
}
"""

RUST = """
use zeus::turbo;
async fn load() -> zeus::Result<()> { Ok(()) }
fn run() {
    assert_eq!(std::mem::size_of::<usize>(), WIDTH);
    assert_eq!(std::mem::size_of::<zeus::sys::ZeusThreeProperties>(), 112 + 6 * WIDTH);
    let group = zeus::three::Group::new().unwrap();
    group.position.set(7.5, 1.0, 2.0);
    group.updateMatrixWorld().unwrap();
    assert_eq!(group.matrixWorld.get().elements[12], 7.5);
    drop(group);
    if turbo::count() > 1 {
        if turbo::id() == 0 { turbo::try_send(1,7,&[42]).unwrap(); }
        turbo::barrier().unwrap();
        if turbo::id() == 1 {
            let mut a = [0];
            turbo::try_recv(0,7,&mut a).unwrap();
            assert_eq!(a,[42]);
        }
        turbo::barrier().unwrap();
    } else {
        assert_eq!(std::thread::spawn(|| 40+2).join().unwrap(),42);
    }
    zeus::log("native OK");
    if turbo::count() == 1 { zeus::close_game(); }
}
zeus::game!(load,run);
"""

HIGH = """
#include <web.h>
#include <turbo.h>
#include <zeus_three.h>
#include <string.h>
int main(void) {
    size_t target = 65537;
    if (__builtin_wasm_memory_grow(0, target - __builtin_wasm_memory_size(0)) == (size_t)-1) return 1;
    char *text = (char *)0x100000080ULL;
    volatile unsigned *value = (volatile unsigned *)0x100000100ULL;
    ZeusThreeProperties *props = (ZeusThreeProperties *)0x100000200ULL;
    float *world = (float *)0x100000400ULL;
    unsigned rank = turboRank();
    *value = 0x31415000 + rank;
    ZeusThree node = zeusThreeCreate(ZEUS_THREE_GROUP);
    if (!node || !zeusThreeGet(node, props)) return 2;
    props->position[0] = 4 + rank;
    if (!zeusThreeUpdate(props, 1) || !zeusThreeMatrixWorld(node, world)) return 3;
    if (turboCount() > 1 && turboBarrier()) return 4;
    if (*value != 0x31415000 + rank || world[12] != 4 + rank) return 5;
    zeusThreeRelease(node);
    strcpy(text, "native OK");
    consoleLog(text);
    if (turboCount() == 1) windowClose();
    return 0;
}
"""


def test(out, lang, width, options):
    name = lang + str(width)
    project = out / name
    game = project / "game"
    env = dict(os.environ, ZEUS_TARGET=f"wasm{width}")
    tool = bin_dir / "zeus-cart"
    def run(*args):
        subprocess.run(args, env=env, cwd=root, check=True, timeout=900)
    run(tool, "new", "--lang", "c" if lang == "high" else lang, project)
    if lang == "rust":
        (project / "src/lib.rs").write_text(RUST.replace("WIDTH", str(width//8)), encoding="utf-8")
        run(tool, "build", project)
    else:
        source = project / f"main.{'cpp' if lang == 'cpp' else 'c'}"
        source.write_text(HIGH if lang == "high" else C, encoding="utf-8")
        run(bash, "sdk/build.sh", "-o", game / "main.wasm", source, f"-DWIDTH={width//8}")
    path = game / "manifest.json"
    manifest = json.loads(path.read_text(encoding="utf-8"))
    for ranks in (1, 2):
        manifest["turbo"] = ranks > 1
        path.write_text(json.dumps(manifest), encoding="utf-8")
        cart = out / (name + ".zcart")
        run(tool, "pack", game, "-o", cart)
        result = subprocess.run([player, cart, "--headless", "--data", out / "data",
                                 "--timeout", "20", "--frames", "10000", "--ranks", str(ranks),
                                 *options], capture_output=True, timeout=40)
        report = json.loads(result.stdout)
        if (result.returncode or report["errors"] or report["end_reason"] != "game_exit"
                or report["startup"]["ranks"] != ranks or result.stderr.count(b"native OK") != ranks):
            raise RuntimeError((name, ranks, result.stderr.decode(errors="replace"), report))
        print(f"{name} passed with {ranks} rank(s)", flush=True)


def test_js_high(out, options):
    game = out / "js-high"
    game.mkdir()
    (game / "main.js").write_bytes((root / "tests/js/high.js").read_bytes())
    (game / "manifest.json").write_text(json.dumps(dict(version=3, kind="js", age=0,
        id="org.zeus.test.high", title="High addresses", turbo=True, entry="main.js",
        wasmHelpers=["wide.wasm"])), encoding="utf-8")
    # (memory (export "memory") i64 65537 262144)
    (game / "wide.wasm").write_bytes(bytes.fromhex(
        "0061736d01000000 05080105818004808010 070a01066d656d6f72790200"))
    packed = out / "js-high.zcart"
    subprocess.run([bin_dir / "zeus-cart", "pack", game, "-o", packed], check=True)
    proc = subprocess.run([player, packed, "--headless", "--ranks", "2",
                           "--data", out / "data", "--timeout", "30", "--frames", "100000",
                           *options], capture_output=True, timeout=60)
    report = json.loads(proc.stdout)
    if (proc.returncode or report["errors"] or report["end_reason"] != "game_exit"
            or report["startup"]["ranks"] != 2
            or not all(f"JS high OK {i}" in report["log"] for i in range(2))):
        raise RuntimeError((proc.stderr.decode(errors="replace"), report))
    print("JavaScript wasm64 helper passed on both ranks", flush=True)


def check_high_memory():
    # A Turbo cartridge shares 80% of host RAM across all its ranks.
    if sys.platform != "linux":
        return
    ram = os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE")
    limit = Path("/sys/fs/cgroup/memory.max")
    if limit.is_file():
        maximum = limit.read_text().strip()
        if maximum.isdecimal():
            ram = min(ram, int(maximum))
    print(f"High-address tests: {ram / 2**30:.2f} GiB host RAM after any cgroup limit", flush=True)
    if ram // 5 * 4 < 2 * (2**32 + 65536):
        raise SystemExit("Insufficient RAM for two 4 GiB + 64 KiB ranks. Use a larger runner for --high.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--languages", nargs="+", default=["c","cpp","rust"], choices=["c","cpp","rust"])
    parser.add_argument("--widths", nargs="+", type=int, default=[32,64], choices=[32,64])
    parser.add_argument("--high", action="store_true", help="use over 4 GiB per rank in native and JavaScript games")
    parser.add_argument("--software-gpu", action="store_true")
    args = parser.parse_args()
    options = ["--software-gpu"] if args.software_gpu else []
    with tempfile.TemporaryDirectory(dir=root / "target") as tmp:
        for width in args.widths:
            for lang in args.languages:
                test(Path(tmp), lang, width, options)
        if args.high:
            check_high_memory()
            test(Path(tmp), "high", 64, options)
            test_js_high(Path(tmp), options)
