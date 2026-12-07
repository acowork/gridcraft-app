#!/usr/bin/env python3
"""Strip symbol/debug metadata from a hosted app's wasm bundle, keeping codegen untouched.

Only the custom sections `name` (symbol names) and `.debug*` (DWARF) are removed; every
code, data and import section is copied byte for byte, so runtime speed is unchanged and
no re-encoding (which is what `wasm-opt -Oz` would do) is involved.

The rebuilt wasm is a different file, so the `integrity="sha384-..."` attributes that
trunk wrote into ui/index.html for it are recomputed, otherwise the browser refuses to
load the module.

usage: strip-wasm.py <stage-app-dir>        (the directory holding ui/ and app.toml)
"""
import base64
import hashlib
import os
import re
import sys


def read_leb(d, i):
    value = shift = 0
    while True:
        b = d[i]
        i += 1
        value |= (b & 0x7F) << shift
        shift += 7
        if not b & 0x80:
            return value, i


def encode_leb(value):
    out = bytearray()
    while True:
        b = value & 0x7F
        value >>= 7
        if value:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def is_droppable(section_id, name):
    if section_id != 0:
        return False
    return name == "name" or name.startswith(".debug")


def strip(data):
    """Return the module with droppable custom sections removed, and the bytes dropped."""
    out = bytearray(data[:8])
    i = 8
    dropped = 0
    while i < len(data):
        start = i
        section_id = data[i]
        i += 1
        size, i = read_leb(data, i)
        payload_start = i
        name = ""
        if section_id == 0:
            n, j = read_leb(data, i)
            name = data[j:j + n].decode("utf-8", "replace")
        i = payload_start + size
        if is_droppable(section_id, name):
            dropped += i - start
            continue
        payload = data[payload_start:i]
        out.append(section_id)
        out += encode_leb(size)
        out += payload
    return bytes(out), dropped


def sha384_integrity(path):
    digest = hashlib.sha384(open(path, "rb").read()).digest()
    return "sha384-" + base64.b64encode(digest).decode("ascii")


def main():
    stage = sys.argv[1]
    ui = os.path.join(stage, "ui")
    index_path = os.path.join(ui, "index.html")
    index = open(index_path, encoding="utf-8").read()
    total_before = total_after = 0

    for name in sorted(os.listdir(ui)):
        if not name.endswith(".wasm"):
            continue
        path = os.path.join(ui, name)
        data = open(path, "rb").read()
        total_before += len(data)
        stripped, dropped = strip(data)
        if not dropped:
            total_after += len(data)
            print(f"  {name}: nothing to strip")
            continue
        open(path, "wb").write(stripped)
        total_after += len(stripped)
        new_integrity = sha384_integrity(path)
        pattern = re.compile(r'(href="\./' + re.escape(name) + r'"[^>]*?integrity=")[^"]+(")')
        index, hits = pattern.subn(lambda m: m.group(1) + new_integrity + m.group(2), index)
        print(f"  {name}: {len(data)/1e6:.1f}MB -> {len(stripped)/1e6:.1f}MB "
              f"(dropped {dropped/1e6:.1f}MB, integrity rewritten {hits}x)")
        if not hits:
            print(f"    warning: no integrity attribute referenced {name}")

    open(index_path, "w", encoding="utf-8", newline="").write(index)
    print(f"  wasm total {total_before/1e6:.1f}MB -> {total_after/1e6:.1f}MB")


if __name__ == "__main__":
    main()