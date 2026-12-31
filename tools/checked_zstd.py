"""Independent libzstd reader/writer for the small fixtures used by the test tools."""
import ctypes as c
import json
import os
from pathlib import Path
import struct
import sys

CHUNK = 1 << 20
MAGIC = b"ZCART3\r\n"
if os.name == "nt":
    default = Path(os.environ["ProgramFiles"]) / "Git/mingw64/bin/libzstd.dll"
elif sys.platform == "darwin":
    default = "/opt/homebrew/opt/zstd/lib/libzstd.dylib"
else:
    default = "libzstd.so.1"
lib = c.CDLL(os.getenv("ZEUS_LIBZSTD", str(default)))
ptr, size = c.c_void_p, c.c_size_t


def signature(name, result, *args):
    fun = getattr(lib, "ZSTD_" + name)
    fun.restype, fun.argtypes = result, args
    return fun


is_error = signature("isError", c.c_uint, size)
find_size = signature("findFrameCompressedSize", size, ptr, size)
decompress = signature("decompress", size, ptr, size, ptr, size)
create = signature("createCCtx", ptr)
set_parameter = signature("CCtx_setParameter", size, ptr, c.c_int, c.c_int)
compress = signature("compress2", size, ptr, ptr, size, ptr, size)
free = signature("freeCCtx", size, ptr)


def checked(n):
    if is_error(n):
        raise ValueError("Zstd operation failed")
    return n


def frames(data):
    out = c.create_string_buffer(CHUNK)
    while data:
        n = checked(find_size(data, len(data)))
        if data[:4] != b"\x28\xb5\x2f\xfd" or not data[4] & 4:
            raise ValueError("missing Zstd checksum")
        yield out[:checked(decompress(out, CHUNK, data, n))]
        data = data[n:]


def encode(data):
    ctx = create()
    if not ctx:
        raise MemoryError()
    try:
        checked(set_parameter(ctx, 201, 1))  # ZSTD_c_checksumFlag
        out = c.create_string_buffer(2 * CHUNK)
        packed = bytearray()
        for i in range(0, max(len(data), 1), CHUNK):
            part = data[i:i + CHUNK]
            packed += out[:checked(compress(ctx, out, len(out), part, len(part)))]
        return bytes(packed)
    finally:
        free(ctx)


def read_json(path):
    return json.loads(b"".join(frames(path.read_bytes())))


def write_json(path, value):
    path.write_bytes(encode(json.dumps(value).encode()))


def read_cart(path):
    parts = frames(path.read_bytes())
    header = next(parts)
    if not header.startswith(MAGIC):
        raise ValueError("expected v3 cartridge")
    length, = struct.unpack_from("<I", header, 8)
    while len(header) < 12 + length:
        header += next(parts)
    files = {}
    for name, length in json.loads(header[12:]):
        data = b"".join(next(parts) for _ in range(max(1, (length + CHUNK - 1) // CHUNK)))
        if len(data) != length:
            raise ValueError(name)
        files[name] = data
    if next(parts, None) is not None:
        raise ValueError("trailing data")
    return files


def write_cart(path, files):
    directory = json.dumps([(name, len(data)) for name, data in files.items()]).encode()
    with path.open("wb") as out:
        out.write(encode(MAGIC + struct.pack("<I", len(directory)) + directory))
        for data in files.values():
            out.write(encode(data))


if __name__ == "__main__":
    import sys
    print(json.dumps(read_json(Path(sys.argv[1])), indent=2))
