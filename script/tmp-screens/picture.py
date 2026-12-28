import struct, sys, zlib

width, height = 1600, 1000
circles = [(300, 250, 190, (255, 220, 0)), (1150, 320, 260, (0, 230, 180)), (750, 720, 220, (255, 60, 140)), (1400, 850, 150, (255, 255, 255))]
rows = bytearray()
for y in range(height):
    rows.append(0)
    for x in range(width):
        color = (40 + 215 * x // width, 60 + 120 * y // height, 255 - 180 * x // width)
        if (x + y) % 160 < 24:
            color = (250, 140, 20)
        for cx, cy, radius, fill in circles:
            if (x - cx) ** 2 + (y - cy) ** 2 < radius ** 2:
                color = fill
        rows.extend(color)

def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
with open(sys.argv[1], "wb") as file:
    file.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(bytes(rows), 6)) + chunk(b"IEND", b""))
