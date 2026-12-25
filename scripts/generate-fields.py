#!/usr/bin/env python3
"""Writes the code that repeats the fields of the schemas; uses only the standard library.

schemas/engine-input/1.json and schemas/results/1.json say each field once. From them come:

- bindings/python/python/mamut_engine/_schema_types.py, the types of the documents, and
- crates/engine-toml/src/convert/analysis/schema_fields.rs, the fields of the TOML blocks that
  match JSON.

After changing a schema, run it with --write. --check says whether a file is out of date.
"""
import argparse
import json
from pathlib import Path
import sys
import textwrap

ROOT = Path(__file__).resolve().parent.parent
PYTHON = "bindings/python/python/mamut_engine/_schema_types.py"
RUST = "crates/engine-toml/src/convert/analysis/schema_fields.rs"

# Python names of the objects that a schema writes in place, without a name in $defs. A new one
# without an entry here takes the name of its parent and its field.
NAMES = {
    "Input": {
        "options": "InputOptions",
        "winkler/0": "InputWinklerK",
        "winkler/1": "InputWinklerKyKz",
        "analysis/linearStatic": "LinearStaticAnalysis",
        "analysis/pDelta": "PDeltaAnalysis",
        "analysis/pDeltaCombinations": "PDeltaCombinationsAnalysis",
        "analysis/modal": "ModalAnalysis",
        "analysis/responseSpectrum": "SpectrumAnalysis",
        "analysis/nonlinearStatic": "NonlinearStaticAnalysis",
        "analysis/soilProfile": "SoilProfileAnalysis",
        "analysis/consolidation1d": "Consolidation1dAnalysis",
        "analysis/buckling.linear": "BucklingLinearAnalysis",
        "analysis/timeHistory": "TimeHistoryAnalysis",
        "analysis/pushover": "PushoverAnalysis",
        "analysis/concreteSections": "ConcreteSectionsAnalysis",
        "analysis/retainingWalls": "RetainingWallsAnalysis",
        "analysis/connections": "ConnectionsAnalysis",
        "analysis/cableNetwork": "CableNetworkAnalysis",
        "analysis/powerLines": "PowerLinesAnalysis",
        "analysis/tanks": "TanksAnalysis",
        "analysis/silos": "SilosAnalysis",
        "analysis/gravityDams": "GravityDamsAnalysis",
        "analysis/masonry": "MasonryAnalysis",
        "analysis/steelMembers": "SteelMembersAnalysis",
        "analysis/slopes": "SlopesAnalysis",
        "analysis/liquefaction": "LiquefactionAnalysis",
        "analysis/sheetWalls": "SheetWallsAnalysis",
        "analysis/siteResponse": "SiteResponseAnalysis",
        "analysis/piles": "PilesAnalysis",
        "analysis/harmonic": "HarmonicAnalysis",
        "analysis/randomVibration": "RandomVibrationAnalysis",
        "analysis/movingLoads": "MovingLoadsAnalysis",
        "analysis/footfall": "FootfallAnalysis",
        "analysis/raft": "RaftAnalysis",
        "analysis/solids": "SolidsAnalysis",
        "pushover_options/control": "InputPushoverControl",
        "slab_punching/perimeters": "InputSlab_perimeter",
        "slab_punching/perimeters/reinforcement": "InputSlab_reinforcement",
        "foundation_soil/sliding": "InputFoundation_sliding",
        "foundation_soil/bearing": "InputFoundation_bearing",
        "foundation_soil/bearing/rigidity": "InputFoundation_rigidity",
        "foundation_soil/bearing/seismic": "InputFoundation_seismic",
        "foundation_layer/consolidation": "InputFoundation_consolidation",
        "foundation_layer/consolidation/indices": "InputFoundation_indices",
        "foundations/straps": "InputFoundation_strap",
        "footing_design/more_columns": "InputFooting_column",
        "strap_design/columns": "InputStrap_column",
        "foundations/weight_factors": "InputFoundation_weight_factor",
        "foundations/resistance_factors": "InputFoundation_resistance_factors",
        "foundations/settlement": "InputFoundation_settlement",
        "retaining_walls/resistance_factors": "InputFoundation_resistance_factors",
        "retaining_walls/concrete_design": "InputRetaining_design",
        "retaining_wall/stem": "InputRetaining_stem",
        "retaining_wall/key": "InputRetaining_key",
        "retaining_wall/concrete": "InputRetaining_concrete",
        "retaining_front/passive": "InputRetaining_passive",
        "retaining_case/factors": "InputRetaining_factors",
        "masonry_options/concrete_design": "InputRetaining_design",
        "pile_layer/consolidation": "InputFoundation_consolidation",
        "pile_layer/consolidation/indices": "InputFoundation_indices",
    },
    "Result": {
        "shell/points": "ResultShellPoint",
        "member_shape/points": "ResultShape_point",
        "section_state/strains": "ResultStrainRange",
        "pushover_result/control": "InputPushoverControl",
        "concrete_slab/chosen": "ResultSlab_options",
        "concrete_footing/chosen": "ResultSlab_options",
        "retaining_wall/coefficients": "ResultRetaining_coefficients",
    },
}
# TOML blocks that match JSON, by the definition that has their fields.
BLOCKS = ("concrete_sections_options", "concrete_design", "foundations",
          "retaining_walls", "connections", "cable_network", "power_lines", "tanks", "silos", "gravity_dams", "masonry_options", "steel_members", "steel_design", "slopes_options", "liquefaction_options", "sheet_walls_options",
          "site_response_options", "piles", "time_history_options", "harmonic_options",
          "random_vibration_options", "moving_loads_options", "footfall_options", "shell_bed", "shell_material", "shell_section",
          "shell_temperature", "varying_load", "edge_load", "raft_options", "solids")

SCALARS = {"number": "float", "string": "str", "boolean": "bool", "integer": "int",
           "null": "None"}


def capital(name):
    return name[0].upper() + name[1:]


def target(value):
    return value["$ref"].removeprefix("#/$defs/")


class Types:
    """TypedDict of every object of a schema, with the names of its $defs."""

    def __init__(self, prefix, schema, done):
        self.prefix, self.schema, self.done, self.out = prefix, schema, done, []

    def document(self, name):
        aliases = []
        for key, value in self.schema["$defs"].items():
            if "properties" in value:
                self.table(self.prefix + capital(key), value, key)
            else:
                text = self.annotation(value, key)
                aliases.append(f"{self.prefix}{capital(key)}: TypeAlias = {text}\n")
        self.table(name, self.schema, "")
        # Unlike annotations, an alias is evaluated at once: its classes go before it.
        return self.out + aliases

    def annotation(self, value, path):
        if "$ref" in value:
            return self.prefix + capital(target(value))
        if "oneOf" in value:
            return " | ".join(self.annotation(branch, self.branch(branch, path, index))
                              for index, branch in enumerate(value["oneOf"]))
        if "enum" in value or "const" in value:
            return f"Literal[{', '.join(repr(v) for v in value.get('enum', [value.get('const')]))}]"
        if isinstance(value["type"], list):
            return " | ".join(self.annotation({**value, "type": kind}, path)
                              for kind in value["type"])
        if value["type"] == "array":
            return f"list[{self.annotation(value['items'], path)}]"
        if value["type"] == "object":
            name = NAMES[self.prefix].get(path)
            name = name or self.prefix + capital(path.replace("/", "_"))
            self.table(name, value, path)
            return name
        return SCALARS[value["type"]]

    @staticmethod
    def branch(value, path, index):
        method = value.get("properties", {}).get("method", {})
        return f"{path}/{method.get('const', index)}"

    def table(self, name, value, path):
        fields = {key: (self.annotation(field, f"{path}/{key}".lstrip("/")),
                        field.get("description"))
                  for key, field in value["properties"].items()}
        if name in self.done:
            if self.done[name] != set(fields):
                raise ValueError(f"Two objects with different fields share the name {name}")
            return
        self.done[name] = set(fields)
        required = [key for key in fields if key in value.get("required", [])]
        optional = [key for key in fields if key not in required]
        doc = value.get("description")
        if not optional:
            self.emit(name, "TypedDict", fields, required, doc)
        elif not required:
            self.emit(name, "TypedDict, total=False", fields, optional, doc)
        else:
            self.emit(f"{name}Required", "TypedDict", fields, required, None)
            self.emit(name, f"{name}Required, total=False", fields, optional, doc)

    def emit(self, name, bases, fields, keys, doc):
        # A class cannot have a field called from.
        if not all(key.isidentifier() and key != "from" for key in keys):
            if bases != "TypedDict":
                raise ValueError(f"{name}: an optional field needs a valid Python name")
            body = "".join(f'    "{key}": "{fields[key][0]}",\n' for key in keys)
            self.out.append(f'{name} = TypedDict("{name}", {{\n{body}}})\n')
            return
        text = "\n    ".join(textwrap.wrap(doc or "", 94))
        text = f'    """{text}"""\n' if text else ""
        body = "".join(comment(fields[key][1]) + f"    {key}: {fields[key][0]}\n" for key in keys)
        self.out.append(f"class {name}({bases}):\n{text}{body}")


def comment(description):
    return "".join(f"    # {line}\n" for line in textwrap.wrap(description or "", 94))


def python_types(schemas):
    done = {}
    parts = Types("Input", schemas["Input"], done).document("ModelDocument")
    parts += Types("Result", schemas["Result"], done).document("ResultsDocument")
    head = ('"""Types of engine-input/1 and results/1. Written by scripts/generate-fields.py: '
            'change the schema."""\n'
            "from __future__ import annotations\n\n"
            "from typing import Literal, TypeAlias, TypedDict\n\n")
    return head + "\n".join(parts)


class Tables:
    """Field lists of the TOML blocks; a oneOf is one list with the fields of all its branches."""

    def __init__(self, defs):
        self.defs, self.lists = defs, {}

    def resolve(self, value, name):
        while "$ref" in value:
            name = target(value)
            value = self.defs[name]
        return value, name

    def branches(self, value, name):
        value, _ = self.resolve(value, name)
        if "oneOf" in value:
            return [branch for item in value["oneOf"] for branch in self.branches(item, name)]
        return [value]

    def table(self, value, name):
        """Name of the list of an object."""
        value, name = self.resolve(value, name)
        branches = self.branches(value, name)
        fields = {}
        for branch in branches:
            for key, field in branch["properties"].items():
                fields.setdefault(key, field)
        lines = []
        for key, field in fields.items():
            need = all(key in branch.get("required", []) for branch in branches)
            kinds = {self.kind(branch["properties"][key], f"{name}_{key}")
                     for branch in branches if key in branch["properties"]}
            if len(kinds) != 1:
                raise ValueError(f"{name}/{key} changes its kind between branches")
            lines.append(f'    {"need" if need else "may"}("{key}", {kinds.pop()}),\n')
        text = "".join(lines)
        for known, other in self.lists.items():
            if other == text:
                return known
        self.lists[name.upper()] = text
        return name.upper()

    def kind(self, value, name):
        value, name = self.resolve(value, name)
        if "oneOf" in value or value.get("type") == "object":
            return f"Table({self.table(value, name)})"
        if "enum" in value or "const" in value:
            value = {"type": "string"}
        if value["type"] != "array":
            return {"number": "Number", "integer": "Integer", "boolean": "Flag",
                    "string": "Text"}[value["type"]]
        item = self.kind(value["items"], name)
        if item.startswith("Table("):
            return item.replace("Table(", "Tables(", 1)
        if item == "Numbers":
            inner, _ = self.resolve(value["items"], name)
            return "Pairs" if inner.get("minItems") == inner.get("maxItems") == 2 else "Rows"
        return {"Number": "Numbers", "Integer": "Integers", "Text": "Texts",
                "Integers": "IntegerRows", "Pairs": "PairLists"}[item]


def rust_tables(schema):
    tables = Tables(schema["$defs"])
    for name in BLOCKS:
        tables.table(schema["$defs"][name], name)
    kinds = ["Flag", "Integer", "IntegerRows", "Integers", "Number", "Numbers", "PairLists", "Pairs", "Rows",
             "Table", "Tables", "Text", "Texts"]
    head = ("// SPDX-License-Identifier: AGPL-3.0-only\n\n"
            "//! Fields of the TOML blocks that match JSON. Written by scripts/generate-fields.py:\n"
            "//! change the schema.\n\n"
            "use super::fields::{\n    may, need, Field,\n"
            f"    Kind::{{{', '.join(kinds)}}},\n}};\n")
    public = {name.upper() for name in BLOCKS}
    return head + "".join(
        f'\n{"pub(super) " if name in public else ""}const {name}: &[Field] = &[\n{text}];\n'
        for name, text in tables.lists.items())


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--write", action="store_true")
    write = parser.parse_args().write
    schemas = {prefix: json.loads((ROOT / f"schemas/{kind}/1.json").read_bytes())
               for prefix, kind in (("Input", "engine-input"), ("Result", "results"))}
    stale = []
    for name, text in ((PYTHON, python_types(schemas)), (RUST, rust_tables(schemas["Input"]))):
        path = ROOT / name
        if write:
            path.write_text(text, encoding="utf-8", newline="\n")
        elif not path.is_file() or path.read_text(encoding="utf-8") != text:
            stale.append(name)
    if stale:
        sys.exit(f"Out of date: {', '.join(stale)}. Run python3 scripts/generate-fields.py --write")


if __name__ == "__main__":
    main()
