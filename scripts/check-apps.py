#!/usr/bin/env python3
"""Compares the engine with all the applications at once, in both directions.

Usage: python3 scripts/check-apps.py --engine PATH/mamut-engine FOLDER

FOLDER has the checkouts of the applications of docs/integration/applications.json. `mamut-engine
usage` compares one application with the engine and believes the reasons that it writes. This looks
at what only shows with all of them, and at their code:

- uncovered: a method, a block, or a field of the input that no application writes,
- unheard: a result that says that something fails, in a block that an application reads without it,
- false_reason: an application leaves something to another one that does not do it,
- already_available: the engine has something that the list still says it lacks,
- outdated: an entry of the list that is no longer true,
- versions: applications with different engines, and
- usage: what `mamut-engine usage` finds.

What is known and not done yet is in `pending`, with its owner. What nobody needs is in `settled`,
with its reason. A new gap is in neither, and the check fails until somebody decides.

A field counts as written or read if its name is in the code of the application, without its tests
and its generated types. A name that the code also uses for something else hides a gap, so a clean
check does not prove that every field is on a screen.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
CONFIG = ROOT / "docs/integration/applications.json"
SCHEMAS = ROOT / "crates/engine-api/schemas"
CODE = {".ts", ".vue", ".rs", ".js", ".mjs"}
NOT_CODE = re.compile(r"(^|/)(tests?|fixtures|vendor|node_modules|dist|target|generated)/|\.test\.|\.d\.ts$")
# Names of results that say that something fails or is missing.
ALERTS = {"failure", "unstable", "reason", "unmet", "beyond_curves", "no_hinge", "unbalanced",
          "toe_yields", "within_curve", "rotation_capacity", "unresisted", "left_out",
          "toe_exhausted"}
COMMON = {"schema", "units", "analyses", "options"}


def within(path, whole):
    return path == whole or path.startswith((whole + ".", whole + "="))


def covers(entry, path):
    """An entry names a path and all that is in it, or with `*.` the end of any path."""
    if entry.startswith("*."):
        return ("." + path + ".").find(entry[1:] + ".") >= 0
    return within(path, entry)


class Schema:
    """Fields of a JSON Schema, through its references and alternatives."""

    def __init__(self, name):
        self.root = json.loads((SCHEMAS / name).read_text())

    def alternatives(self, schemas):
        found, todo = [], list(schemas)
        while todo:
            schema = todo.pop()
            if not isinstance(schema, dict) or any(schema is f for f in found):
                continue
            found.append(schema)
            if "$ref" in schema:
                target = self.root
                for key in schema["$ref"].removeprefix("#/").split("/"):
                    target = target[key]
                todo.append(target)
            for key in ("allOf", "oneOf", "anyOf", "prefixItems"):
                todo += schema.get(key, [])
            todo += [schema[k] for k in ("then", "else", "items", "additionalProperties") if k in schema]
        return found

    def fields(self, schemas):
        found = {}
        for schema in self.alternatives(schemas):
            for name, field in schema.get("properties", {}).items():
                if isinstance(field, dict):
                    found.setdefault(name, []).append(field)
        return found

    def walk(self, schemas, path, visit, above=frozenset()):
        """Calls visit(path, name) from the outside in; a false answer does not go deeper."""
        for name, field in self.fields(schemas).items():
            key = (name, *sorted(id(s) for s in self.alternatives(field)))
            if key not in above and visit(f"{path}.{name}", name):
                self.walk(field, f"{path}.{name}", visit, above | {key})


class App:
    def __init__(self, folder, name, own, engine):
        self.name, self.folder = name, folder / name
        if not (self.folder / "engine-usage.json").exists():
            sys.exit(f"{self.folder} has no engine-usage.json")
        self.declared = json.loads((self.folder / "engine-usage.json").read_text())
        run = subprocess.run([engine, "usage", str(self.folder / "engine-usage.json")], capture_output=True, text=True)
        try:
            self.report = json.loads(run.stdout)
            self.used = self.report["used"]
        except (ValueError, KeyError):
            sys.exit(f"{name}: mamut-engine usage failed: {run.stderr or run.stdout}")
        listed = subprocess.run(["git", "-C", str(self.folder), "ls-files", "-co", "--exclude-standard", *own["code"]],
                                capture_output=True, text=True, check=True).stdout.split("\n")
        skipped = set(own.get("types", []))
        missing = [p for p in skipped if not (self.folder / p).exists()]
        if missing:
            sys.exit(f"{name}: {missing} do not exist")
        paths = [p for p in listed if Path(p).suffix in CODE and not NOT_CODE.search(p) and p not in skipped]
        self.files = [set(re.findall(r"\w+", (self.folder / p).read_text(errors="ignore")))
                      for p in paths if (self.folder / p).exists()]
        if not self.files:
            sys.exit(f"{name}: no code in {own['code']}")
        self.words = set().union(*self.files)
        self.engine = self.version(own["engine"])

    def version(self, where):
        """Commit of the engine: in the name of its package, or in results that it wrote."""
        text = (self.folder / where).read_text()
        found = re.search(r"mamut-engine-wasm-[\d.]+-g([0-9a-f]+)\.tgz", text) or re.search(r'"git_commit":\s*"([0-9a-f]+)"', text)
        return found.group(1)[:8] if found else None

    def near(self, block):
        """Words of the files that name a block."""
        return set().union(*(words for words in self.files if block in words))


def gaps(apps):
    """(kind, path, application or None, what happens)."""
    found = []
    given, results = Schema("engine-input-1.json"), Schema("results-1.json")
    every = sorted({a for app in apps for a in app.report["used"] + app.report["not_used"]})
    for area in every:
        if not any(area in app.used for app in apps):
            found.append(("uncovered", area, None, "no application uses it"))

    def written(area, schemas):
        users = [app for app in apps if any(within(u, area) for u in app.used)]
        if not users:
            return
        words = set().union(*(app.words for app in users))

        def visit(path, name):
            if name not in words:
                found.append(("uncovered", path, None, "not in the code of " + ", ".join(a.name for a in users)))
            return name in words
        given.walk(schemas, area, visit)

    top = given.fields([given.root])
    for analysis in given.alternatives(top["analyses"]):
        method = analysis.get("properties", {}).get("method", {}).get("const")
        if method:
            written(f"method:{method}", given.fields([analysis]).get("options", []))
    for block, schemas in top.items():
        if block not in COMMON:
            for name, field in given.fields(schemas).items():
                written(f"input:{block}.{name}", field)

    for block, schemas in results.fields([results.root]).items():
        near = {app: app.near(block) for app in apps}
        readers = [app for app in apps if near[app]]

        def visit(path, name):
            if name in ALERTS:
                # Each application that reads what holds the alert has to read the alert.
                holders = path.removeprefix("results:").split(".")[:-1]
                for app in readers:
                    if name not in near[app] and all(h in near[app] for h in holders):
                        found.append(("unheard", path, app.name, f"{app.name} reads {block} without it"))
            return any(name in near[app] for app in readers)
        if visit(f"results:{block}", block):
            results.walk(schemas, f"results:{block}", visit)

    for app in apps:
        for entry in app.declared["not_used"]:
            for other in apps:
                if other is app or other.name not in entry["why"]:
                    continue
                for area in every:
                    # A longer path is the reason of its own part.
                    own = all(len(e["path"]) <= len(entry["path"]) for e in app.declared["not_used"] if within(area, e["path"]))
                    if within(area, entry["path"]) and own and not any(area in a.used for a in apps):
                        found.append(("false_reason", area, app.name, f"{app.name} leaves it to {other.name}, which does not use it"))
        for f in app.report["findings"]:
            found.append(("usage", f["path"] or f["feature"], app.name, f["cause"]))
    return found


def available(engine, paths):
    """Those of these paths that the engine has."""
    declaration = {"schema": "engine-usage/1", "app": "check-apps",
                   "features": [{"id": "asked", "own": ["-"], "missing": paths}]}
    run = subprocess.run([engine, "usage", "/dev/stdin"], input=json.dumps(declaration), capture_output=True, text=True)
    return [f["path"] for f in json.loads(run.stdout)["findings"] if f["kind"] == "already_available"]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--engine", required=True, help="command line of the engine to compare with")
    parser.add_argument("--list", action="store_true", help="also write what is pending")
    parser.add_argument("folder", type=Path)
    args = parser.parse_args()
    config = json.loads(CONFIG.read_text())
    apps = [App(args.folder, name, own, args.engine) for name, own in config["applications"].items()]
    known = [(kind, e, path) for kind in ("pending", "settled") for e in config[kind] for path in e["paths"]]
    failures, seen = [], set()
    for kind, path, app, cause in gaps(apps):
        entries = [i for i, (_, e, own) in enumerate(known) if covers(own, path) and e.get("app") in (None, app)]
        # A false reason is always wrong: the gap can wait, the sentence cannot.
        if not entries or kind in ("false_reason", "usage"):
            failures.append(f"{kind}: {path}: {cause}")
        seen.update(entries)
    for i, (kind, _, path) in enumerate(known):
        if i not in seen:
            failures.append(f"outdated: {path}: {kind} in {CONFIG.name}, and it is no longer a gap")
    asked = {e["path"]: e for e in config["asked"]}
    for path in available(args.engine, list(asked)):
        failures.append(f"already_available: {path}: connect it in {', '.join(asked[path]['apps'])} and take it out of `asked`")
    versions = {app.name: app.engine for app in apps}
    if len(set(versions.values())) > 1 or None in versions.values():
        failures.append(f"versions: {versions}")
    if args.list:
        for e in config["pending"]:
            print(f"pending, {e['owner']}: {e['what']}: {', '.join(e['paths'])}")
        for e in config["asked"]:
            print(f"pending, engine for {', '.join(e['apps'])}: {e['path']}: {e['what']}")
    for failure in failures:
        print(failure, file=sys.stderr)
    print(f"{len(apps)} applications, {len(config['pending'])} pending, {len(config['asked'])} asked of the engine, "
          f"{len(config['settled'])} settled, {len(failures)} failures")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
