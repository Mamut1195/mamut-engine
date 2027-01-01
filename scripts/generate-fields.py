#!/usr/bin/env python3
"""Writes the code that repeats the fields of the schemas; uses only the standard library.

schemas/engine-input/1.json and schemas/results/1.json say each field once. From them come:

- bindings/python/python/mamut_engine/_schema_types.py, the types of the documents,
- bindings/python/python/mamut_engine/_areas.py, a function for each method of AREAS, and
- crates/engine-toml/src/convert/analysis/schema_fields.rs, the fields of the TOML blocks that
  match JSON.

"unit" is the SI unit of a number in the schema, and "1" that of a number without one. A list has
the unit of each column. {"field": {"value": unit}} chooses it by the value of a field beside it.
"given" is the unit written beside the $ref that leads there. Units with W or J, those of heat, are
the same in every system. Every number of AREAS needs its unit.

After changing a schema, run it with --write. --check says whether a file is out of date.
"""
import argparse
import json
from pathlib import Path
import re
import sys
import textwrap

ROOT = Path(__file__).resolve().parent.parent
PYTHON = "bindings/python/python/mamut_engine/_schema_types.py"
AREAS_FILE = "bindings/python/python/mamut_engine/_areas.py"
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
        "analysis/compositeBeams": "CompositeBeamsAnalysis",
        "analysis/silos": "SilosAnalysis",
        "analysis/gravityDams": "GravityDamsAnalysis",
        "analysis/masonry": "MasonryAnalysis",
        "analysis/steelMembers": "SteelMembersAnalysis",
        "analysis/slopes": "SlopesAnalysis",
        "analysis/liquefaction": "LiquefactionAnalysis",
        "analysis/sheetWalls": "SheetWallsAnalysis",
        "analysis/siteResponse": "SiteResponseAnalysis",
        "analysis/recordSpectrum": "RecordSpectrumAnalysis",
        "analysis/soilTests": "SoilTestsAnalysis",
        "analysis/groundImprovement": "GroundImprovementAnalysis",
        "analysis/soilStructure": "SoilStructureAnalysis",
        "analysis/piles": "PilesAnalysis",
        "analysis/harmonic": "HarmonicAnalysis",
        "analysis/randomVibration": "RandomVibrationAnalysis",
        "analysis/movingLoads": "MovingLoadsAnalysis",
        "analysis/footfall": "FootfallAnalysis",
        "analysis/raft": "RaftAnalysis",
        "analysis/stagedConstruction": "StagedConstructionAnalysis",
        "analysis/solids": "SolidsAnalysis",
        "analysis/footings": "FootingsAnalysis",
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
        "footings_options/straps": "InputFoundation_strap",
        "footings_options/weight_factors": "InputFoundation_weight_factor",
        "footings_options/resistance_factors": "InputFoundation_resistance_factors",
        "footings_options/settlement": "InputFoundation_settlement",
        "footings_options/concrete_design": "InputFootings_design",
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
          "retaining_walls", "connections", "cable_network", "power_lines", "tanks", "composite_beams", "silos", "gravity_dams", "masonry_options", "steel_members", "steel_design", "slopes_options", "liquefaction_options", "sheet_walls_options",
          "site_response_options", "piles", "time_history_options", "harmonic_options",
          "random_vibration_options", "moving_loads_options", "footfall_options", "shell_bed", "member_bed", "shell_material", "shell_section",
          "record_spectrum_options", "soil_tests_options", "ground_improvement_options", "soil_structure_options", "base_springs",
          "consolidation_drains", "consolidation_lift", "consolidation_goal", "consolidation_secondary",
          "shell_temperature", "varying_load", "edge_load", "prescribed", "raft_options", "solids", "load_envelope", "connection_design", "masonry_design", "fibers", "steel_shape", "hinge", "isolator", "rigid_link", "edge_panel", "bay_strut", "pushover_options",
          "staged_options", "footings_options")

# Methods without a structure, with the Python module whose run calls each one. A new one needs its
# line here, the units of its numbers in the schema, and that module.
AREAS = {
    "retainingWalls": "retaining_walls",
    "connections": "connections",
    "cableNetwork": "cables",
    "powerLines": "power_lines",
    "tanks": "tanks",
    "compositeBeams": "composite_beams",
    "silos": "silos",
    "gravityDams": "dams",
    "masonry": "masonry",
    "steelMembers": "steel",
    "slopes": "slopes",
    "liquefaction": "liquefaction",
    "sheetWalls": "sheet_walls",
    "siteResponse": "site_response",
    "recordSpectrum": "record_spectrum",
    "soilTests": "soil_tests",
    "groundImprovement": "ground_improvement",
    "soilStructure": "soil_structure",
    "piles": "piles",
    "concreteSections": "concrete",
    "solids": "solids",
    "footings": "footings",
}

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
                        field.get("description"), unit_note(field))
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
            body = "".join(f'    "{key}": "{fields[key][0]}",{fields[key][2]}\n' for key in keys)
            self.out.append(f'{name} = TypedDict("{name}", {{\n{body}}})\n')
            return
        text = "\n    ".join(textwrap.wrap(doc or "", 94))
        text = f'    """{text}"""\n' if text else ""
        body = "".join(comment(fields[key][1]) + f"    {key}: {fields[key][0]}{fields[key][2]}\n"
                       for key in keys)
        self.out.append(f"class {name}({bases}):\n{text}{body}")


def comment(description):
    return "".join(f"    # {line}\n" for line in textwrap.wrap(description or "", 94))


def unit_note(field):
    """Comment with the unit of a field, for whoever reads its type in an editor."""
    unit = field.get("unit", "1")
    if isinstance(unit, dict):
        return f"  # unit by {next(iter(unit))}"
    if unit == "1" or "$ref" in field or "given" in str(unit):
        return ""
    return f"  # {unit if isinstance(unit, str) else '[' + ', '.join(unit) + ']'}"


UNIT = re.compile(r"(1|given|Pa|kg|W|J|(N|m|s|K|rad)([²³⁴]|\^6)?)([·/](N|m|s|K|rad)[²³⁴]?)*")


def object_fields(defs, value):
    """Name and schema of each field of an object, in all its branches."""
    if "$ref" in value:
        return object_fields(defs, defs[target(value)])
    return [*value.get("properties", {}).items(),
            *(field for branch in value.get("oneOf", []) for field in object_fields(defs, branch))]


def check_units(defs, value, path, seen):
    """Fails if a number that value reaches has no unit, or one that cannot be converted."""
    if "$ref" in value:
        name = target(value)
        if name not in seen:
            seen.add(name)
            check_units(defs, defs[name], name, seen)
        return
    fields = {}
    for key, field in object_fields(defs, value):
        # The conversion does not look for the branch: a name has one unit in all of them.
        if fields.setdefault(key, field).get("unit") != field.get("unit"):
            raise ValueError(f"{path}/{key} changes its unit between branches")
        check_units(defs, field, f"{path}/{key}", seen)
    columns, inner = None, value
    while inner.get("type") == "array":
        columns, inner = inner, inner["items"]
    if inner is not value and inner.get("type") != "number":
        check_units(defs, inner, path, seen)
    if inner.get("type") != "number":
        return
    unit = value.get("unit")
    units = [unit]
    if isinstance(unit, dict):
        units = [u for by_value in unit.values() for u in by_value.values()]
    elif isinstance(unit, list):
        units = unit
        if not columns or not columns.get("minItems") == columns.get("maxItems") == len(unit):
            raise ValueError(f"{path}: a unit for each column needs as many columns")
    if not all(isinstance(u, str) and UNIT.fullmatch(u) for u in units):
        raise ValueError(f'{path} needs its SI "unit", "1" without one; not {unit!r}')


def python_areas(schema):
    """A function for each of AREAS, with the fields of its options as arguments."""
    defs = schema["$defs"]
    names = {}
    types = Types("Input", schema, names)
    types.document("ModelDocument")
    methods = {branch["properties"]["method"]["const"]: branch["properties"].get("options")
               for branch in defs["analysis"]["oneOf"]}
    imports, out = set(), []
    for method in AREAS:
        name = target(methods[method])
        options = defs[name]
        check_units(defs, options, name, {name})
        required = options.get("required", [])
        arguments, docs = [], []
        for key, field in options["properties"].items():
            kind = types.annotation(field, f"{name}/{key}")
            imports.update(re.findall(r"Input\w+", kind))
            arguments.append((key not in required,
                              f"{key}: {kind}" + ("" if key in required else " | None = None")))
            inner = field.get("items", field)
            text = field.get("description") or (
                defs[target(inner)] if "$ref" in inner else inner).get("description", "")
            text = re.split(r"(?<=\.)\s", text)[0] + unit_note(field).replace("  # ", " In ")
            if text:
                docs.append(f"{key}: {text.strip()}")
        text = options["description"].replace(
            "The structural model, cases, and combinations must be empty. ", "").replace(
            " The structural model, cases, and combinations must be empty.", "")
        docs.append("The numbers go in units, and so do the results; an SI unit in these texts says "
                    "which quantity a number is."
                    + (" Those with W or J are the same in every system."
                       if method == "solids" else ""))
        doc = "\n\n".join("\n".join(textwrap.wrap(t, 94, initial_indent="    ",
                                                 subsequent_indent="    ")) for t in [text, *docs])
        arguments = [a for _, a in sorted(arguments, key=lambda a: a[0])]
        lines = ",\n        ".join([*arguments, 'units: UnitSystem = "SI"',
                                    "cancel: CancelToken | None = None"])
        given = ", ".join(f'"{key}": {key}' for key in options["properties"])
        call = "\n".join(textwrap.wrap(f'{{{given}}}, units, cancel)', 88,
                                       initial_indent=" " * 8, subsequent_indent=" " * 9))
        out.append(f"def {snake(method)}(\n        *, {lines}) -> Results:\n"
                   f'    """{doc.strip()}\n    """\n'
                   f'    return run_alone("{method}",\n{call}\n')
    head = ('"""Methods without a structure, one function each. Written by '
            'scripts/generate-fields.py: change the\nschema. Each module of MODULES has its own as '
            'run."""\n'
            "from __future__ import annotations\n\n"
            "from ._standalone import run_alone\n"
            "from .facade import CancelToken, Results\n"
            "from .types import (\n"
            + "".join(f"    {name},\n" for name in sorted(imports)) + ")\n"
            "from .units import UnitSystem\n\n"
            "MODULES = {\n" + "".join(f'    "{m}": "{n}",\n' for m, n in AREAS.items()) + "}\n")
    return head + "\n\n" + "\n\n".join(out)


def snake(method):
    return re.sub("([A-Z])", r"_\1", method).lower()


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
            whole = all(isinstance(v, int) for v in value.get("enum", [""]))
            value = {"type": "integer" if whole else "string"}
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
    # Two definitions with the same fields share one list.
    known = {name: tables.table(schema["$defs"][name], name) for name in BLOCKS}
    same = "".join(f"\npub(super) const {name.upper()}: &[Field] = {other};\n"
                   for name, other in known.items() if other != name.upper())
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
        for name, text in tables.lists.items()) + same


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--write", action="store_true")
    write = parser.parse_args().write
    schemas = {prefix: json.loads((ROOT / f"schemas/{kind}/1.json").read_bytes())
               for prefix, kind in (("Input", "engine-input"), ("Result", "results"))}
    stale = []
    for name, text in ((PYTHON, python_types(schemas)),
                       (AREAS_FILE, python_areas(schemas["Input"])),
                       (RUST, rust_tables(schemas["Input"]))):
        path = ROOT / name
        if write:
            path.write_text(text, encoding="utf-8", newline="\n")
        elif not path.is_file() or path.read_text(encoding="utf-8") != text:
            stale.append(name)
    if stale:
        sys.exit(f"Out of date: {', '.join(stale)}. Run python3 scripts/generate-fields.py --write")


if __name__ == "__main__":
    main()
