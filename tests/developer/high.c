/* A volatile write above wasm32, followed by an observable read and write. */
int main(void) {
    if (__builtin_wasm_memory_grow(0, 65537) == (unsigned long)-1) return 1;
    volatile unsigned *high = (unsigned *)0x100000008ULL;
    *high = 0x12345678;
    *high += 1; /* source breakpoint */
    return *high == 1 ? 0 : 2;
}
