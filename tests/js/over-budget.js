// A maximum above the cartridge budget must be rejected before allocating.
// A zero initial length keeps this test safe even if that check regresses.
try {
    new SharedArrayBuffer(0, { maxByteLength: Number.MAX_SAFE_INTEGER });
    throw Error("Missing cartridge budget check");
} catch (error) {
    if (!(error instanceof RangeError) || error.message !== "SharedArrayBuffer exceeds cartridge RAM")
        throw error;
}
const bytes = new Uint8Array(new SharedArrayBuffer(65536));
bytes[0] = 52;
await new Promise(done => setTimeout(done, 1000));
if (bytes[0] !== 52) throw Error("Shared memory did not recover");
console.log("Budget rejection and recovery OK");
Zeus.exit();
