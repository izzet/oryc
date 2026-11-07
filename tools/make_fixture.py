"""Generate a deterministic, multi-page PDF without TeX or third-party packages."""
import argparse
from pathlib import Path


def make_pdf(revision: int) -> bytes:
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>", b"", b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    pages = []
    for page in range(1, 7):
        page_id = len(objects) + 1
        pages.append(page_id)
        content_id = page_id + 1
        objects.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>".encode())
        content = f"BT /F1 24 Tf 72 700 Td (SSHPDF verification - revision {revision:04d}) Tj 0 -50 Td (Page {page} of 6) Tj ET".encode()
        objects.append(f"<< /Length {len(content)} >>\nstream\n".encode() + content + b"\nendstream")
    objects[1] = f"<< /Type /Pages /Count 6 /Kids [{' '.join(f'{page} 0 R' for page in pages)}] >>".encode()
    outlines = len(objects) + 1
    objects[0] = f"<< /Type /Catalog /Pages 2 0 R /Outlines {outlines} 0 R >>".encode()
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


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("output", type=Path)
    parser.add_argument("--revision", type=int, default=1)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(make_pdf(args.revision))
