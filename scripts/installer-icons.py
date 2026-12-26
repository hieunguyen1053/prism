"""Extract the existing PNGs in Prism.icns for the desktop installers."""
from pathlib import Path
import struct
import sys

data = Path("assets/Prism.icns").read_bytes()
output = Path(sys.argv[1])
offset = 8
images = {}
while offset < len(data):
    length = struct.unpack_from(">I", data, offset + 4)[0]
    if length < 8 or offset + length > len(data):
        raise SystemExit("Invalid ICNS record")
    image = data[offset + 8:offset + length]
    if image.startswith(b"\x89PNG\r\n\x1a\n"):
        width, height = struct.unpack_from(">II", image, 16)
        if width == height:
            images[width] = image
    offset += length

if output.suffix == ".ico":
    sizes = (32, 64, 128, 256)
    offset = 6 + 16 * len(sizes)
    with output.open("xb") as icon:
        icon.write(struct.pack("<HHH", 0, 1, len(sizes)))
        for size in sizes:
            length = len(images[size])
            icon.write(struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, length, offset))
            offset += length
        for size in sizes:
            icon.write(images[size])
else:
    for size in (32, 64, 128, 256, 512):
        folder = output / f"{size}x{size}" / "apps"
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "com.logitropic.prism.png").write_bytes(images[size])
