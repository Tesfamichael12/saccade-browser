#!/usr/bin/env python3
"""Check that the Rust and Blood versions count the same number of tokens.

Usage: python3 blood/compare_tokens.py RUST_PROGRAM BLOOD_PROGRAM [--texts 20000] [--seed N]

It uses random texts of many kinds, files of this repository and texts longer than 64 KiB.
"""

import argparse
import json
import random
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORDS = ("Add to cart checkout Price: $12.50 user's WE'LL don't i'm I'Ve he'd 'S 'ſ iPhone HTMLParser camelCase "
         "ሰላም ለዓለም ግዛ ወደ ቅርጫት ጨምር አዲስ አበባ። ብር ፣ éclair naïve Straße ΑΒΓαβγ ǅungla 你好世界 日本語テキスト 한국어 "
         "مرحبا שלום हिन्दी ไทย 👍 👩‍👩‍👧 🇪🇹 ½ ٣٤ Ⅷ e\u0301 a\u0308\u0323 <|endoftext|> <|im_start|> fn main() {} "
         "https://example.com/a?b=c&d=e#f \\n /// ---- ==== != <= 1234567 3.14159 0x1F").split(" ")
SPACES = [" ", " ", " ", "  ", "\n", "\r\n", "\n\n", "\t", "\u00a0", "\u2003", "\u3000", "\u0085", "", "/", "\n/"]
RANGES = [(32, 126), (0, 31), (0xA0, 0x24F), (0x300, 0x36F), (0x370, 0x5FF), (0x1200, 0x139F), (0x2000, 0x206F),
          (0x2150, 0x218F), (0x4E00, 0x4FFF), (0xFE00, 0xFE0F), (0x1F300, 0x1FAFF), (0x1, 0xD7FF), (0xE000, 0x10FFFF)]


def text_of(rng: random.Random, sources: list[str]) -> str:
    kind = rng.randrange(7)
    size = rng.choice([1, 3, 10, 40, 200])
    if kind == 0:
        return "".join(rng.choice(WORDS) + rng.choice(SPACES) for _ in range(size))
    if kind == 1:
        return "".join(chr(rng.randint(*rng.choice(RANGES))) for _ in range(size))
    if kind == 2:
        low, high = rng.choice(RANGES)
        return "".join(chr(rng.randint(low, high)) for _ in range(size))
    if kind == 3:
        part = rng.choice([" ", "\n", " \n", "a", "0", "-", "=", "ሀ", "ab", "\t ", "é", "!", "'s", "🙂"])
        return part * rng.randint(1, size * 20) + rng.choice(["", "x", " x", "\n", "1"])
    if kind == 4:
        source = rng.choice(sources)
        at = rng.randrange(len(source))
        return source[at:at + size * 10]
    if kind == 5:
        return "".join(rng.choice("aAbBzZ09'sStT \n\r/.-_ሀመ\u0301ǅʰªſ") for _ in range(size))
    return " ".join(str(rng.randrange(10 ** rng.randint(1, 12))) for _ in range(size))


def count(program: str, texts: list[str]) -> tuple[list[int], float]:
    start = time.monotonic()
    done = subprocess.run([program, "count"], input=json.dumps(texts), capture_output=True, text=True, check=True)
    return json.loads(done.stdout), time.monotonic() - start


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("rust")
    parser.add_argument("blood")
    parser.add_argument("--texts", type=int, default=20_000)
    parser.add_argument("--seed", type=int, default=random.randrange(10 ** 9))
    options = parser.parse_args()
    rng = random.Random(options.seed)
    files = [*ROOT.glob("src/*.rs"), *ROOT.glob("docs/**/*.md"), *ROOT.glob("bench/pages/*.html")]
    sources = [path.read_text("utf-8") for path in files]
    texts = [text_of(rng, sources) for _ in range(options.texts)]
    texts += sources
    # Around and over the size that is counted in one go, with characters of every length at the cut.
    for part in ["ሀ", "a", " ", "🙂", "é", "ab ", "\n", "ሰላም ", "0"]:
        for extra in range(4):
            texts.append("x" * extra + part * (70_000 // len(part.encode())))
    rust, rust_time = count(options.rust, texts)
    blood, blood_time = count(options.blood, texts)
    wrong = [index for index, pair in enumerate(zip(rust, blood, strict=True)) if pair[0] != pair[1]]
    for index in wrong[:10]:
        print(f"Rust {rust[index]}, Blood {blood[index]}: {texts[index][:80]!r}")
    print(f"{len(texts) - len(wrong)} of {len(texts)} texts have the same count (seed {options.seed}, {sum(rust)} tokens)")
    print(f"time with start-up: Rust {rust_time:.2f} s, Blood {blood_time:.2f} s")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
