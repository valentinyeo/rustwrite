#!/usr/bin/env python3
"""Mutation proof for formal-verify-zigwrite: verifier must fail when invariant is broken."""
import subprocess
import sys


def main() -> int:
    mutated = subprocess.run(
        ["cargo", "test", "--test", "formal_invariants", "--features", "break-invariant"],
        capture_output=True,
        text=True,
    )
    if mutated.returncode == 0:
        print("FAIL: formal_invariants passed under --features break-invariant!", file=sys.stderr)
        print(mutated.stdout, file=sys.stderr)
        return 1
    print("OK: mutated build failed formal_invariants as expected.")

    clean = subprocess.run(
        ["cargo", "test", "--test", "formal_invariants"],
        capture_output=True,
        text=True,
    )
    if clean.returncode != 0:
        print("FAIL: clean build failed formal_invariants!", file=sys.stderr)
        print(clean.stdout, file=sys.stderr)
        print(clean.stderr, file=sys.stderr)
        return 1
    print("PASS: formal-verify-zigwrite mutation check succeeded.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
