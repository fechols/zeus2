// Ordinary JS arrays keep their elements on the V8 heap. With compressed
// pointers the default 40 arrays hold 640 MiB of small integers per rank.
const { count = 40, holdMs = 0 } = globalThis.heapTest ?? {};
const blocks = [];
const rank = Zeus.mpi?.rank ?? 0;
for (let i = 0; i < count; i++) {
    blocks.push(new Array(4 * 1024 * 1024).fill(i + rank));
    if (i % 8 === 7) await new Promise(done => setTimeout(done, 0));
}

// Keep every rank's allocations live at the same time for sampling.
if (Zeus.mpi) await Zeus.mpi.barrier();
if (holdMs) await new Promise(done => setTimeout(done, holdMs));
for (const [i, block] of blocks.entries()) {
    if (block[0] !== i + rank || block.at(-1) !== i + rank) throw Error("Lost heap data");
}
console.log("JS heap OK", rank);
if (Zeus.mpi) Zeus.mpi.finalize();
else Zeus.exit();
