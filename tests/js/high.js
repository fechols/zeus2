// Both ranks touch the same offsets in independent, cartridge-declared memories.
const mpi = Zeus.mpi;
const { memory } = (await Zeus.wasm("wide.wasm", {})).exports;
const view = new Uint8Array(memory.buffer);
if (mpi.size !== 2 || view.length !== 2**32 + 65536) throw Error("Unexpected memory or ranks");
const high = 2**32 + 256;
view[256] = 7;
view[high] = 51 + mpi.rank;
view[view.length - 1] = 99;
await mpi.barrier();
if (view[256] !== 7 || view[high] !== 51 + mpi.rank || view.at(-1) !== 99)
    throw Error("Incorrect high address or rank isolation");
console.log("JS high OK", mpi.rank);
await mpi.barrier();
mpi.finalize();
