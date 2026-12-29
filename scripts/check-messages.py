"""Checks that every text of the crates that can reach the user has a translation.

Usage: python3 scripts/check-messages.py

Reads the literals of crates/*/src and compares them with crates/engine-api/messages/texts-*.json,
whose keys are those texts with `{}` for each value. A text that reads the same in both languages
is there too. Fails on a missing text, on one that the code no longer has, and on a translation
whose values do not match.
"""

import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
MESSAGES = ROOT / "crates/engine-api/messages"
# Programs and tests: their texts have their own catalog or never leave the repository.
SKIPPED = re.compile(
    r"engine-(bench|cli|validation|toml|wasm)/|/tests?\.rs|/tests/|examples\.rs|conformance\.rs")
TESTS = re.compile(r"#\[cfg\(test\)\]\s*(#\[[^\]]*\]\s*)*mod \w+ \{")
VALUE = re.compile(r"\{[^{}]*\}")

# What serde writes about a document that does not have the shape of the schema.
SERDE = """
invalid type: integer {}, expected {}
invalid value: integer {}, expected {}
invalid type: floating point {}, expected {}
invalid value: floating point {}, expected {}
invalid type: string {}, expected {}
invalid value: string {}, expected {}
invalid type: boolean {}, expected {}
invalid value: boolean {}, expected {}
invalid type: map, expected {}
invalid type: sequence, expected {}
invalid type: null, expected {}
invalid type: unit value, expected {}
invalid length {}, expected {}
missing field {}
duplicate field {}
unknown field {}, expected {}
unknown field {}, there are no fields
unknown variant {}, expected {}
one of {}
unknown variant {}, expected {} or {}
unknown field {}, expected {} or {}
an array of length {}
a tuple of size {}
{} elements in sequence
{} element in sequence
fewer elements in array
a string
a boolean
a sequence
a map
string or map
u32
usize
u64
f64
{} at line {} column {}
expected value
expected `,` or `}`
expected `,` or `]`
expected `:`
key must be a string
trailing characters
trailing comma
EOF while parsing an object
EOF while parsing a list
EOF while parsing a string
EOF while parsing a value
invalid number
number out of range
invalid escape
data did not match any variant of untagged enum {}
Invalid tag: {}
""".strip().splitlines()


def literals(source):
    """Yields each string literal of a Rust source with its line, outside comments."""
    i = 0
    while i < len(source):
        start = i
        if source.startswith("//", i):
            i = source.find("\n", i) if "\n" in source[i:] else len(source)
        elif source.startswith("/*", i):
            i = source.index("*/", i) + 2
        elif (raw := re.compile(r'(?<!\w)r(#*)"').match(source, i)):
            end = source.index('"' + raw[1], raw.end())
            yield source.count("\n", 0, start) + 1, source[raw.end():end]
            i = end + 1 + len(raw[1])
        elif source[i] == '"':
            i += 1
            while source[i] != '"':
                i += 2 if source[i] == "\\" else 1
            text = re.sub(r"\\\n\s*", "", source[start + 1:i])
            i += 1
            text = text.replace('\\"', '"').replace("\\n", "\n").replace("\\\\", "\\")
            yield source.count("\n", 0, start) + 1, text
        elif (char := re.compile(r"'(\\.[^']*|[^\\'])'").match(source, i)):
            i = char.end()
        else:
            i += 1


def is_message(text):
    """Names of fields, JSON, Rust paths, and evidence are not messages."""
    return (" " in text.strip() and not text.startswith("provenance/") and '":' not in text and "::" not in text
            and re.search(r"[A-Za-z]{2,}", VALUE.sub("", text)))


def texts():
    """The messages of the crates, with the first place of each."""
    found = dict.fromkeys(SERDE, "serde")
    for path in sorted(ROOT.glob("crates/*/src/**/*.rs")):
        name = path.relative_to(ROOT).as_posix()
        if SKIPPED.search(name):
            continue
        source = path.read_text(encoding="utf-8")
        if tests := TESTS.search(source):
            source = source[:tests.start()]
        for line, text in literals(source):
            if is_message(text):
                found.setdefault(VALUE.sub("{}", text), f"{name}:{line}")
    return found


def same_values(text, translation):
    places = re.findall(r"\{(\d*)\}", translation)
    count = text.count("{}")
    return places == [""] * count or sorted(places) == [str(i) for i in range(count)]


def main():
    code = texts()
    problems = []
    for path in sorted(MESSAGES.glob("texts-*.json")):
        catalog = json.loads(path.read_text(encoding="utf-8"))
        problems += [f"{place}: not in {path.name}: {text}"
                     for text, place in code.items() if text not in catalog]
        problems += [f"{path.name}: no longer in the code: {text}"
                     for text in catalog if text not in code]
        problems += [f"{path.name}: its values do not match: {text}"
                     for text, translation in catalog.items() if not same_values(text, translation)]
    print("\n".join(problems) or f"OK: {len(code)} texts")
    return bool(problems)


if __name__ == "__main__":
    sys.exit(main())
