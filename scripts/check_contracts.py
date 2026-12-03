#!/usr/bin/env python3
"""Phase 0 contract smoke checks."""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VECTORS = ROOT / "contracts" / "test-vectors"
REQUIRED_DOCS = [
    ROOT / "contracts" / "errors" / "error-codes.md",
    ROOT / "contracts" / "signaling" / "messages.md",
    ROOT / "contracts" / "media" / "video-fragment.md",
    ROOT / "contracts" / "input" / "input-events.md",
    ROOT / "contracts" / "openapi" / "openapi.yaml",
]
REQUIRED_VECTORS = [
    "error-codes.json",
    "signaling-conn-offer.json",
    "video-fragment-logical.json",
    "video-fragment-binary.json",
    "input-mouse-move.json",
]


def main() -> int:
    missing = [str(p) for p in REQUIRED_DOCS if not p.is_file()]
    if missing:
        print("missing contract docs:", *missing, sep="\n  ")
        return 1

    for name in REQUIRED_VECTORS:
        path = VECTORS / name
        if not path.is_file():
            print(f"missing vector: {path}")
            return 1
        with path.open(encoding="utf-8") as f:
            json.load(f)

    codes = json.loads((VECTORS / "error-codes.json").read_text(encoding="utf-8"))
    if codes.get("version") != 1 or not codes.get("codes"):
        print("error-codes.json invalid shape")
        return 1

    binary = json.loads((VECTORS / "video-fragment-binary.json").read_text(encoding="utf-8"))
    packet_hex = binary.get("packet_hex", "")
    if binary.get("max_video_packet_bytes") != 1200 or not packet_hex:
        print("video-fragment-binary.json invalid shape")
        return 1
    try:
        packet = bytes.fromhex(packet_hex)
    except ValueError:
        print("video-fragment-binary.json packet_hex is not valid hex")
        return 1
    if len(packet) < 36:
        print("video-fragment-binary.json packet shorter than 36-byte header")
        return 1

    print("contracts smoke ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
