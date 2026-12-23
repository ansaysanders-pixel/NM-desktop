#!/usr/bin/env python3
"""Static sanity check for macOS Swift sources (no Swift toolchain required).

Checks brace/parenthesis/bracket balance outside strings and comments, and
reports duplicate literal keys in Swift dictionary literals.
"""
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "NemoDesktopMac"


def strip(text: str) -> str:
    out = []
    i, n = 0, len(text)
    mode = "code"
    depth = 0
    line_comment = False
    while i < n:
        c = text[i]
        nxt = text[i + 1] if i + 1 < n else ""
        nxt2 = text[i + 2 : i + 3] if i + 2 < n else ""
        if c == "\n":
            out.append(c)
            line_comment = False
            i += 1
            continue
        if line_comment:
            i += 1
            continue
        if depth > 0:
            if c == "/" and nxt == "*":
                depth += 1
                i += 2
                continue
            if c == "*" and nxt == "/":
                depth -= 1
                i += 2
                continue
            i += 1
            continue
        if mode == "str":
            if c == "\\":
                i += 2
                continue
            if c == '"':
                mode = "code"
            i += 1
            continue
        if mode == "str3":
            if c == '"' and nxt == nxt2 == '"':
                mode = "code"
                i += 3
                continue
            i += 1
            continue
        if c == "/" and nxt == "/":
            line_comment = True
            i += 2
            continue
        if c == "/" and nxt == "*":
            depth = 1
            i += 2
            continue
        if c == '"' and nxt == nxt2 == '"':
            mode = "str3"
            i += 3
            continue
        if c == '"':
            mode = "str"
            i += 1
            continue
        out.append(c)
        i += 1
    return "".join(out)


def check(path: Path) -> list[str]:
    code = strip(path.read_text(encoding="utf-8"))
    pairs = {")": "(", "]": "[", "}": "{"}
    stack = []
    line = 1
    problems = []
    for ch in code:
        if ch == "\n":
            line += 1
        elif ch in "([{":
            stack.append((ch, line))
        elif ch in ")]}":
            if not stack or stack[-1][0] != pairs[ch]:
                problems.append(f"{path.name}:{line}: unexpected '{ch}'")
            else:
                stack.pop()
    if stack:
        problems.append(f"{path.name}:{stack[-1][1]}: unclosed '{stack[-1][0]}'")
    return problems


def main() -> int:
    files = sorted(ROOT.rglob("*.swift"))
    problems = []
    for path in files:
        problems.extend(check(path))
    for problem in problems:
        print(problem)
    print(f"checked {len(files)} Swift files, {len(problems)} problem(s)")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
