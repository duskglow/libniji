# usage: phpatch.py <elf> <new text p_memsz hex>: set p_filesz = p_memsz of the R+E PT_LOAD (diagnostic copy only)
import struct, sys
path, new = sys.argv[1], int(sys.argv[2], 16)
b = bytearray(open(path, 'rb').read())
phoff, = struct.unpack_from('<Q', b, 0x20)
phentsize, phnum = struct.unpack_from('<HH', b, 0x36)
for i in range(phnum):
    o = phoff + i * phentsize
    ptype, flags, off, vaddr, paddr, filesz, memsz, align = struct.unpack_from('<IIQQQQQQ', b, o)
    if ptype == 1 and flags == 5:
        print(f'text LOAD off={off:#x} vaddr={vaddr:#x} filesz={filesz:#x} memsz={memsz:#x} -> {new:#x}')
        struct.pack_into('<QQ', b, o + 32, new, new)
open(path, 'wb').write(b)
