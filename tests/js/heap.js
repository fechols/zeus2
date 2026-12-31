// Ordinary JS arrays keep their elements on the V8 heap. With compressed
// pointers these 40 arrays hold 640 MiB of small integers per rank.
const blocks = [];
const rank = Zeus.mpi?.rank ?? 0;
for (let i = 0; i < 40; i++) {
    blocks.push(new Array(4 * 1024 * 1024).fill(i + rank));
    if (i % 8 === 7) await new Promise(done => setTimeout(done, 0));
}

// Keep both ranks' allocations live at the same time.
if (Zeus.mpi) await Zeus.mpi.barrier();
for (const [i, block] of blocks.entries()) {
    if (block[0] !== i + rank || block.at(-1) !== i + rank) throw Error("Lost heap data");
}
console.log("JS heap OK", rank);
if (Zeus.mpi) Zeus.mpi.finalize();
else Zeus.exit();
