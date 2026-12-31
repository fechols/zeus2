// Every rank owns a private row. Exchange boundaries, then sum the rows.
const mpi = Zeus.mpi;
const {rank, size} = mpi;
const row = new Uint8Array(4097).fill(rank);
if (size > 1) {
    const left = (rank + size - 1) % size;
    const right = (rank + 1) % size;
    const incoming = await mpi.sendrecv(right, 1, row, left, 1);
    if (incoming[0] !== left) throw Error("Bad boundary");
}
const sum = await mpi.reduce(0, 2, new Uint32Array([rank]), (result, value) => {
    new Uint32Array(result.buffer)[0] += new Uint32Array(value.buffer)[0];
});
if (!rank) {
    if (new Uint32Array(sum.buffer)[0] !== size*(size-1)/2) throw Error("Bad reduction");
    console.log("Turbo exchange OK", size);
}
await mpi.barrier();
mpi.finalize();
