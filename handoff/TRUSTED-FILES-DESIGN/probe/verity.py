"""Can an unprivileged process enable fs-verity on a file it wrote, in directory argv[1]?
Prints the outcome of FS_IOC_ENABLE_VERITY (kernel Documentation/filesystems/fsverity.rst),
then whether the file still opens for writing and what FS_IOC_MEASURE_VERITY returns."""
import errno, fcntl, os, struct, sys

FS_IOC_ENABLE_VERITY = 0x40806685
FS_IOC_MEASURE_VERITY = 0xC0046686
path = os.path.join(sys.argv[1], "tfd-verity-probe")
with open(path, "wb") as f:
    f.write(b"x" * 10000)
    f.flush()
    os.fsync(f.fileno())
fd = os.open(path, os.O_RDONLY)
# struct fsverity_enable_arg: version, hash_algorithm (1 = SHA-256), block_size, salt_size,
# salt_ptr, sig_size, reserved1, sig_ptr, reserved2[11]
arg = struct.pack("=IIIIQIIQ88x", 1, 1, 4096, 0, 0, 0, 0, 0)
try:
    fcntl.ioctl(fd, FS_IOC_ENABLE_VERITY, arg)
    print("enable: ok")
except OSError as e:
    print("enable:", errno.errorcode.get(e.errno, e.errno))
buf = bytearray(struct.pack("=HH", 0, 64) + bytes(64))
try:
    fcntl.ioctl(fd, FS_IOC_MEASURE_VERITY, buf)
    alg, size = struct.unpack_from("=HH", buf)
    print("measure: alg", alg, "size", size, bytes(buf[4:4 + size]).hex()[:16] + "...")
except OSError as e:
    print("measure:", errno.errorcode.get(e.errno, e.errno))
os.close(fd)
try:
    os.close(os.open(path, os.O_WRONLY))
    print("open for write: ok")
except OSError as e:
    print("open for write:", errno.errorcode.get(e.errno, e.errno))
os.unlink(path)
