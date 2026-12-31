export default function contact(c) {
    if (typeof Zeus !== "undefined" || typeof WebAssembly !== "undefined")
        throw new Error("Unexpected device access");
    c.accept = 0;
}
