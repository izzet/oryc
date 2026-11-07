"""Build a plain PDF-page placeholder ICO for the feasibility executable."""
import struct
from pathlib import Path

size = 32
pixels = bytearray()
for y in range(size):
    for x in range(size):
        is_page = 8 <= x < 24 and 4 <= y < 28
        pixels.extend((235, 235, 235, 255) if is_page else (45, 33, 24, 255))
bitmap = struct.pack('<IIIHHIIIIII', 40, size, size * 2, 1, 32, 0, len(pixels), 0, 0, 0, 0) + pixels + bytes(size * 4)
icon = struct.pack('<HHH', 0, 1, 1) + struct.pack('<BBBBHHII', size, size, 0, 0, 1, 32, len(bitmap), 22) + bitmap
output = Path(__file__).parent / 'src-tauri/icons/icon.ico'
output.parent.mkdir(parents=True, exist_ok=True)
output.write_bytes(icon)
