"""Generate a deterministic, multi-page PDF without TeX or third-party packages."""
import argparse
from pathlib import Path


def make_pdf(revision: int, grouped: bool = False) -> bytes:
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>", b"", b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    pages = []
    for page in range(1, 7):
        page_id = len(objects) + 1
        pages.append(page_id)
        content_id = page_id + 1
        objects.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>".encode())
        content = f"BT /F1 24 Tf 72 700 Td (Oryc verification - revision {revision:04d}) Tj 0 -50 Td (Page {page} of 6) Tj ET".encode()
        if page == 1:
            content += b"\nBT /F1 12 Tf 72 570 Td ([1]) Tj 50 0 Td ([2]) Tj 50 0 Td ([4]) Tj 50 0 Td (Section 2) Tj ET"
            content += b"\nBT /F1 12 Tf 72 430 Td (Figure 1) Tj 100 0 Td (Table 1) Tj ET"
            if grouped:
                content += b"\nBT /F1 12 Tf 72 535 Td ([1-8]) Tj 0 -35 Td ([1,4-6]) Tj 0 -35 Td ([7-9]) Tj ET"
                content += b"\nBT /F1 12 Tf 72 390 Td (Wrapped citation [2-) Tj 0 -15 Td (6] continues here.) Tj ET"
        references = []
        if page == 5 and grouped:
            content += b"\nBT /F1 12 Tf 72 570 Td (Body text beside the bibliography.) Tj 0 -16 Td (The bibliography starts in the right column.) Tj ET"
            content += b"\nBT /F1 16 Tf 330 600 Td (References) Tj ET"
            references = [(1, 330, 570), (2, 330, 522)]
        if page == 6:
            if grouped:
                references = [(3, 72, 570), (4, 72, 522), (5, 72, 474), (6, 330, 570), (7, 330, 522), (8, 330, 474)]
            else:
                content += b"\nBT /F1 16 Tf 72 600 Td (References) Tj ET"
                references = [(1, 72, 570), (2, 72, 522), (3, 72, 474), (4, 330, 570), (5, 330, 522), (6, 330, 474)]
        if references:
            for label, x, y in references:
                year = ", 2026" if grouped else ""
                content += f"\nBT /F1 12 Tf {x} {y} Td ([{label}] Author {label}. Reference {label}.) Tj 18 -16 Td (Unique entry {label}, revision {revision:04d}{year}.) Tj ET".encode()
        objects.append(f"<< /Length {len(content)} >>\nstream\n".encode() + content + b"\nendstream")
    annotation_ids = []
    for source_x, target_x, target_y in [(72, 330 if grouped else 72, 582), (122, 330 if grouped else 72, 534), (172, 72 if grouped else 330, 534 if grouped else 582), (222, 72, 700)]:
        annotation_ids.append(len(objects) + 1)
        target = pages[4] if grouped and source_x in [72, 122] else pages[5] if source_x != 222 else pages[1]
        objects.append(f"<< /Type /Annot /Subtype /Link /Rect [{source_x} 567 {source_x + 18} 582] /Border [0 0 0] /Dest [{target} 0 R /XYZ {target_x} {target_y} null] >>".encode())
    if grouped:
        for left, bottom, right, top, target_page, x, y in [
            (75, 532, 82, 547, 5, 330, 582), (86, 532, 93, 547, 6, 330, 486),
            (75, 497, 82, 512, 5, 330, 582), (85, 497, 92, 512, 6, 72, 534), (96, 497, 103, 512, 6, 330, 582),
            (75, 462, 82, 477, 6, 330, 534),
            (164, 387, 171, 402, 5, 330, 534), (72, 372, 79, 387, 6, 330, 582),
        ]:
            annotation_ids.append(len(objects) + 1)
            objects.append(f"<< /Type /Annot /Subtype /Link /Rect [{left} {bottom} {right} {top}] /Border [0 0 0] /Dest [{pages[target_page-1]} 0 R /XYZ {x} {y} null] >>".encode())
    for left, right, destination, border in [(72, 115, "figure.1", 0), (172, 212, "table.1", 1)]:
        annotation_ids.append(len(objects) + 1)
        objects.append(f"<< /Type /Annot /Subtype /Link /Rect [{left} 427 {right} 442] /Border [0 0 {border}] /C [1 0 0] /Dest ({destination}) >>".encode())
    objects[pages[0] - 1] = objects[pages[0] - 1][:-2] + f" /Annots [{' '.join(f'{a} 0 R' for a in annotation_ids)}] >>".encode()
    objects[1] = f"<< /Type /Pages /Count 6 /Kids [{' '.join(f'{page} 0 R' for page in pages)}] >>".encode()
    outlines = len(objects) + 1
    objects[0] = f"<< /Type /Catalog /Pages 2 0 R /Outlines {outlines} 0 R /Dests << /figure.1 [{pages[2]} 0 R /XYZ 72 700 null] /table.1 [{pages[3]} 0 R /XYZ 72 700 null] >> >>".encode()
    objects.extend([
        f"<< /Type /Outlines /First {outlines + 1} 0 R /Last {outlines + 2} 0 R /Count 2 >>".encode(),
        f"<< /Title (Overview) /Parent {outlines} 0 R /Next {outlines + 2} 0 R /Dest [{pages[0]} 0 R /FitH null] >>".encode(),
        f"<< /Title (Experiments) /Parent {outlines} 0 R /Prev {outlines + 1} 0 R /Dest [{pages[4]} 0 R /FitH null] >>".encode(),
    ])
    result = bytearray(b"%PDF-1.4\n")
    offsets = [0]
    for number, obj in enumerate(objects, 1):
        offsets.append(len(result))
        result.extend(f"{number} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(result)
    result.extend(f"xref\n0 {len(offsets)}\n0000000000 65535 f \n".encode())
    for offset in offsets[1:]:
        result.extend(f"{offset:010d} 00000 n \n".encode())
    result.extend(f"trailer\n<< /Size {len(offsets)} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    return bytes(result)


def make_png(revision: int, height: int) -> bytes:
    import struct
    import zlib

    def chunk(kind: bytes, payload: bytes) -> bytes:
        return struct.pack(">I", len(payload)) + kind + payload + struct.pack(">I", zlib.crc32(kind + payload))

    left = bytes((255, 0, 0, 255) if revision == 1 else (0, 0, 255, 255))
    right = bytes((0, 128, 0, 128))
    rows = (b"\0" + left * 24 + right * 24) * height
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", 48, height, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(rows))
        + chunk(b"IEND", b"")
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("output", type=Path)
    parser.add_argument("--revision", type=int, default=1)
    parser.add_argument("--groups", action="store_true")
    parser.add_argument("--png", action="store_true")
    parser.add_argument("--height", type=int, default=32)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(make_png(args.revision, args.height) if args.png else make_pdf(args.revision, args.groups))
