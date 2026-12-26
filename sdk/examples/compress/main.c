/* Compression Streams: a buffer through each format and back. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <web.h>

static const char *const names[] = {"deflate", "deflate-raw", "gzip", "zstd"};
enum { SIZE = 8 << 20 };

int main(void) {
    /* Half of it text, half of it noise. */
    uint8_t *data = malloc(SIZE);
    uint32_t seed = 1;
    for (size_t i = 0; i < SIZE; i++)
        data[i] = i < SIZE / 2 ? "cartridge "[i % 10] : (uint8_t)((seed = seed * 1664525 + 1013904223) >> 24);
    int failures = 0;
    for (int format = 0; format < 4; format++) {
        size_t packed, size;
        const double start = performanceNow();
        void *small = compressArrayBuffer(format, data, SIZE, &packed);
        const double middle = performanceNow();
        void *back = small ? decompressArrayBuffer(format, small, packed, &size) : NULL;
        const bool same = back && size == SIZE && !memcmp(back, data, SIZE);
        printf("%-11s %d -> %zu bytes in %.0f ms, back in %.0f ms: %s\n", names[format], SIZE, packed,
               middle - start, performanceNow() - middle, same ? "the same" : "DIFFERENT");
        /* What is not this format is refused. */
        size_t none = 1;
        const bool refused = !decompressArrayBuffer(format, data, 4096, &none) && !none;
        if (!refused) printf("%s took what it should not have\n", names[format]);
        failures += !same + !refused;
        free(small);
        free(back);
    }
    /* By hand, a few bytes at a time. */
    const char text[] = "hello, zeus";
    char packed[64], back[64];
    CompressionStream to = compressionStream(COMPRESSION_FORMAT_GZIP);
    streamWrite(to, text, sizeof text);
    streamClose(to);
    const int64_t n = streamRead(to, packed, sizeof packed);
    streamCancel(to);
    DecompressionStream from = decompressionStream(COMPRESSION_FORMAT_GZIP);
    int64_t m = 0, got = 0;
    for (int64_t i = 0; i < n && got >= 0; i += 5) {
        streamWrite(from, packed + i, n - i < 5 ? (size_t)(n - i) : 5);
        if ((got = streamRead(from, back + m, sizeof back - (size_t)m)) > 0) m += got;
    }
    streamClose(from);
    if ((got = streamRead(from, back + m, sizeof back - (size_t)m)) > 0) m += got;
    streamCancel(from);
    const bool same = got >= 0 && m == sizeof text && !strcmp(back, text);
    printf("by hand: %lld bytes of gzip, %s\n", (long long)n, same ? back : "DIFFERENT");
    failures += !same + (compressionStream(9) != 0);
    printf(failures ? "compression: %d FAILED\n" : "compression: all well\n", failures);
    fflush(stdout);
    windowClose();
    return failures != 0;
}
