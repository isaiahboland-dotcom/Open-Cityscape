#!/usr/bin/env python3
"""Reference oracle for gro-inspector (stdlib only).

Cross-checks the Rust tool's parsing on PKZIP .gro archives (including nested
.gro entries up to MAX_DEPTH) and loose .wld/.mdl/.tex/.ecl/.ini files or
directories containing them.

Usage:
    oracle_gro_inspector.py <input>... [--baseline-gro SS1.gro] [--json out.json] [--hex 48] [--all]
"""
import io
import json
import os
import sys
import zipfile

INTERESTING_EXT = {"wld", "mdl", "tex", "ecl", "ini", "gro"}
LOOSE_EXT = {"wld", "mdl", "tex", "ecl", "ini"}
MAX_DEPTH = 3
DUMP_CAP = 40
HEAD_HEX_LEN = 16


def ext_of(name):
    base = name.replace("\\", "/").rsplit("/", 1)[-1]
    if "." not in base:
        return ""
    return base.rsplit(".", 1)[-1].lower()


def printable_prefix(data):
    out = bytearray()
    for b in data[:32]:
        if not (0x20 <= b <= 0x7E):
            break
        out.append(b)
    return out.decode("ascii").rstrip() or "(binary)"


def head_hex(data):
    return data[:HEAD_HEX_LEN].hex()


def inspect_zip(fileobj, depth, prefix_path, out, errors):
    try:
        zf = zipfile.ZipFile(fileobj, "r")
    except Exception as e:
        errors.append(f"{prefix_path}: failed to open as PKZIP: {e}")
        return
    with zf:
        for info in zf.infolist():
            if info.is_dir():
                continue
            name = info.filename.replace("\\", "/")
            crc_ok = True
            data = b""
            try:
                data = zf.read(info)
            except Exception as e:
                errors.append(f"{prefix_path}{name}: read/CRC error: {e}")
                crc_ok = False
            size = len(data) if crc_ok else info.file_size
            out.append({
                "path": prefix_path,
                "name": name,
                "size": size,
                "crc_ok": crc_ok,
                "data": data,
            })
            if ext_of(name) == "gro" and depth < MAX_DEPTH and crc_ok:
                nested_path = f"{prefix_path}{name}/"
                inspect_zip(io.BytesIO(data), depth + 1, nested_path, out, errors)


def inspect_dir(directory, root, out, errors):
    try:
        items = sorted(os.listdir(directory))
    except OSError as e:
        errors.append(f"{directory}: cannot read dir: {e}")
        return
    for item in items:
        full = os.path.join(directory, item)
        if os.path.isdir(full):
            inspect_dir(full, root, out, errors)
            continue
        ext = ext_of(item)
        if ext not in LOOSE_EXT:
            continue
        rel = os.path.relpath(full, root).replace("\\", "/")
        try:
            with open(full, "rb") as f:
                data = f.read()
            out.append({
                "path": "",
                "name": rel,
                "size": len(data),
                "crc_ok": True,
                "data": data,
            })
        except OSError as e:
            errors.append(f"{full}: read error: {e}")


def inspect_input(inp, out, errors):
    if os.path.isdir(inp):
        inspect_dir(inp, inp, out, errors)
        return
    ext = ext_of(inp)
    if ext in ("gro", "zip"):
        try:
            with open(inp, "rb") as f:
                inspect_zip(f, 0, "", out, errors)
        except OSError as e:
            errors.append(f"{inp}: cannot open: {e}")
        return
    if ext in LOOSE_EXT:
        try:
            with open(inp, "rb") as f:
                data = f.read()
            out.append({
                "path": "",
                "name": os.path.basename(inp),
                "size": len(data),
                "crc_ok": True,
                "data": data,
            })
        except OSError as e:
            errors.append(f"{inp}: read error: {e}")
        return
    errors.append(f"{inp}: unsupported input type")


def extension_counts(entries):
    counts = {}
    for e in entries:
        ext = ext_of(e["name"]) or "(none)"
        counts[ext] = counts.get(ext, 0) + 1
    return dict(sorted(counts.items()))


def histogram(entries):
    h = {}
    for e in entries:
        ext = ext_of(e["name"])
        if ext == "gro" or ext not in INTERESTING_EXT:
            continue
        pfx = printable_prefix(e["data"])
        h.setdefault(ext, {})
        h[ext][pfx] = h[ext].get(pfx, 0) + 1
    return {k: dict(sorted(v.items())) for k, v in sorted(h.items())}


def main():
    args = sys.argv[1:]
    inputs = []
    baseline = None
    json_out = None
    dump_all = False
    i = 0
    while i < len(args):
        a = args[i]
        if a == "--baseline-gro" and i + 1 < len(args):
            baseline = args[i + 1]
            i += 2
        elif a == "--json" and i + 1 < len(args):
            json_out = args[i + 1]
            i += 2
        elif a == "--hex" and i + 1 < len(args):
            i += 2
        elif a == "--all":
            dump_all = True
            i += 1
        else:
            inputs.append(a)
            i += 1

    if not inputs:
        print("usage: oracle_gro_inspector.py <input>... [--baseline-gro SS1.gro] [--json out.json] [--hex 48] [--all]")
        return 2

    print("oracle_gro_inspector — Cityscape M0 forensics (PKZIP .gro + loose assets)")
    entries, errors = [], []
    for inp in inputs:
        inspect_input(inp, entries, errors)
    entries.sort(key=lambda e: (e["path"], e["name"]))

    ok = sum(1 for e in entries if e["crc_ok"])
    print(f"entries: {len(entries)} parsed; CRC/read ok on {ok}/{len(entries)}")
    for err in errors:
        print(f"  ! {err}")

    counts = extension_counts(entries)
    print("── all extensions ──")
    for ext, n in counts.items():
        print(f"  .{ext:<12} × {n}")

    hist = histogram(entries)
    print("── histogram ──")
    print(json.dumps(hist, indent=2, sort_keys=True))

    if baseline:
        bentries, berrors = [], []
        inspect_input(baseline, bentries, berrors)
        bh = histogram(bentries)
        print("── chunk drift: Cityscape vs baseline ──")
        for ext in sorted(set(hist) | set(bh)):
            for p in sorted(set(hist.get(ext, {})) | set(bh.get(ext, {}))):
                nc = hist.get(ext, {}).get(p, 0)
                nb = bh.get(ext, {}).get(p, 0)
                if nc and not nb:
                    flag = "  ← Cityscape-only"
                elif nb and not nc:
                    flag = "  ← baseline-only (drift!)"
                else:
                    flag = ""
                print(f"  .{ext:<4} {p:<24} city ×{nc:<3} base ×{nb:<3}{flag}")

    if json_out:
        doc = {
            "entries": [
                {
                    "path": e["path"],
                    "name": e["name"],
                    "size": e["size"],
                    "crc_ok": e["crc_ok"],
                    "prefix": printable_prefix(e["data"]),
                    "head_hex": head_hex(e["data"]),
                }
                for e in entries
            ],
            "histogram": hist,
            "extensions": counts,
        }
        with open(json_out, "w", encoding="utf-8") as f:
            json.dump(doc, f, separators=(",", ":"))
        print(f"json report written to {json_out}")

    return 5 if errors or ok < len(entries) else 0


if __name__ == "__main__":
    sys.exit(main())
