#!/usr/bin/env python3
"""Prepare the o200k_base vocabulary for the Blood version.

Run this once before building: python3 blood/make_vocabulary.py

It reads the vocabulary that the Rust version also uses, from the source of the tiktoken-rs crate
(MIT licence; the vocabulary itself was published by OpenAI with tiktoken, also MIT). Cargo must have
downloaded the crate, for example with `cargo fetch`. The result is a ready hash table, so the Blood
program has nothing to prepare when it starts. It is about 4 MB and is not kept in the repository.

Layout, with little-endian 32-bit numbers:
  "SVO1", number of tokens, number of slots (a power of two), 0
  start of each token in the text part, and the end of the last one
  slots: token number + 1, or 0 when empty; found with FNV-1a, then the next slot
  all tokens after each other
"""

import argparse
import base64
import glob
import hashlib
import os
import struct
import sys
from pathlib import Path

SHA256 = "446a9538cb6c348e3516120d7c08b09f57c36495e2acfffe59a5bf8b0cfb1a2d"
HERE = Path(__file__).resolve().parent


def find() -> str | None:
    cargo = os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo"))
    found = glob.glob(f"{cargo}/registry/src/*/tiktoken-rs-*/assets/o200k_base.tiktoken")
    return next((path for path in sorted(found) if digest(path) == SHA256), None)


def digest(path: str) -> str:
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--input", help="o200k_base.tiktoken, when it is not found automatically")
    options = parser.parse_args()
    path = options.input or find()
    if not path or digest(path) != SHA256:
        print("the o200k_base vocabulary was not found; run `cargo fetch` first", file=sys.stderr)
        return 1

    tokens = []
    for number, line in enumerate(Path(path).read_text("ascii").splitlines()):
        text, rank = line.split(" ")
        assert int(rank) == number, "the token numbers have a gap"
        tokens.append(base64.b64decode(text))

    slots = 1 << 19
    table = [0] * slots
    for number, token in enumerate(tokens):
        value = 2166136261
        for byte in token:
            value = (value ^ byte) * 16777619 & 0xFFFFFFFF
        slot = (value ^ value >> 15) % slots
        while table[slot]:
            slot = (slot + 1) % slots
        table[slot] = number + 1

    starts = [0]
    for token in tokens:
        starts.append(starts[-1] + len(token))
    data = b"SVO1" + struct.pack("<3I", len(tokens), slots, 0)
    data += struct.pack(f"<{len(starts)}I", *starts) + struct.pack(f"<{slots}I", *table) + b"".join(tokens)
    target = HERE / "vocabulary" / "o200k_base.bin"
    target.write_bytes(data)
    print(f"{target}: {len(tokens)} tokens, {len(data)} bytes")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
