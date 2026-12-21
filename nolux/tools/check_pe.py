"""List imported DLLs in a PE32+ executable without third-party modules."""
import struct
import sys

path = sys.argv[1]
data = open(path, "rb").read()
pe = struct.unpack_from("<I", data, 0x3C)[0]
assert data[pe:pe + 4] == b"PE\0\0"
coff = pe + 4
sections = struct.unpack_from("<H", data, coff + 2)[0]
optional_size = struct.unpack_from("<H", data, coff + 16)[0]
optional = coff + 20
assert struct.unpack_from("<H", data, optional)[0] == 0x20B, "PE32+ required"
import_rva, _ = struct.unpack_from("<II", data, optional + 112 + 8)
section_table = optional + optional_size
ranges = []
for i in range(sections):
    offset = section_table + i * 40
    virtual_size, virtual_address, raw_size, raw_offset = struct.unpack_from("<IIII", data, offset + 8)
    ranges.append((virtual_address, max(virtual_size, raw_size), raw_offset))

def file_offset(rva):
    for address, size, raw in ranges:
        if address <= rva < address + size:
            return raw + rva - address
    raise ValueError(f"Unmapped RVA: {rva:#x}")

if import_rva:
    descriptor = file_offset(import_rva)
    while any(data[descriptor:descriptor + 20]):
        name_rva = struct.unpack_from("<I", data, descriptor + 12)[0]
        name_offset = file_offset(name_rva)
        end = data.index(b"\0", name_offset)
        print(data[name_offset:end].decode("ascii"))
        descriptor += 20

if b'level="requireAdministrator"' in data:
    raise SystemExit("ERROR: Embedded manifest requests requireAdministrator; must be asInvoker for dual-mode!")
if b'level="asInvoker"' not in data:
    raise SystemExit("ERROR: Embedded manifest missing level=\"asInvoker\"!")
print("Manifest OK: level=\"asInvoker\" (zero UAC on standard launch)")
