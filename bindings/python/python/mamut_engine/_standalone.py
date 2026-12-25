"""Ejecución de un método sin estructura: arma el documento y convierte sus unidades a SI."""
from __future__ import annotations

from dataclasses import replace
from functools import lru_cache
import math
import re
from typing import Any, Mapping, cast

from . import _native
from .errors import InvalidInputError
from .facade import CancelToken, Results, _call, _execute_own, schema
from .types import ModelDocument
from .units import UnitSystem, table, units_of


def run_alone(method: str, options: Mapping[str, Any], units: UnitSystem = "SI",
              cancel: CancelToken | None = None) -> Results:
    """Ejecuta method con un modelo vacío. Una opción que es None se omite."""
    system = units_of(units)
    given = {key: value for key, value in options.items() if value is not None}
    if units != "SI":
        given = _to_si(given, _options(method), units, "")
    empty: dict[str, Any] = {key: [] for key in (
        "nodes", "members", "sections", "laws", "supports", "masses")}
    results = _execute_own(cast(ModelDocument, {
        "schema": "engine-input/1", "units": "SI", "model": {"axes": "Z-up", **empty},
        "cases": [], "combinations": [], "analyses": [{"method": method, "options": given}],
        "options": {"allow_experimental": True}}), cancel)
    return results if units == "SI" else replace(results, _units=system)


@lru_cache(maxsize=None)
def _definitions() -> dict[str, Any]:
    return cast("dict[str, Any]", schema("engine-input/1")["$defs"])


def _options(method: str) -> dict[str, Any]:
    fields = next(branch["properties"] for branch in _definitions()["analysis"]["oneOf"]
                  if branch["properties"]["method"]["const"] == method)
    return cast("dict[str, Any]", fields["options"])


def _to_si(value: Any, spec: Mapping[str, Any], system: UnitSystem, given: str) -> Any:
    """Copia de value con cada número en SI, según el unit que su campo tiene en el esquema.

    given es la unidad que puso quien usa una definición compartida. Lo que no tiene la forma del
    esquema queda igual: el motor lo rechaza y dice dónde."""
    if "$ref" in spec:
        name = spec["$ref"].rsplit("/", 1)[1]
        return _to_si(value, _definitions()[name], system, _fill(spec.get("unit", ""), given))
    if isinstance(value, Mapping):
        fields = _fields(spec)
        converted = {}
        for key, item in value.items():
            field = fields.get(key, {})
            if isinstance(field.get("unit"), dict):
                (chooser, by_value), = field["unit"].items()
                # Sin unidad para ese valor, el valor tampoco existe.
                field = {**field, "unit": by_value.get(value.get(chooser), "1")}
            converted[key] = _to_si(item, field, system, given)
        return converted
    kind = spec
    while kind.get("type") == "array":
        kind = kind["items"]
    if kind.get("type") != "number":
        return ([_to_si(item, spec.get("items", {}), system, given) for item in value]
                if isinstance(value, (list, tuple)) else value)
    unit = spec.get("unit")
    if unit is None:
        raise InvalidInputError("El esquema no dice la unidad de un número; use units=\"SI\"",
                                code="PY-E-INPUT", details={"field": repr(dict(spec))})
    return _numbers(value, unit, system, given)


def _fields(spec: Mapping[str, Any]) -> dict[str, Any]:
    """Campos de un objeto con los de todas sus variantes, que dan una unidad a cada nombre."""
    if "$ref" in spec:
        return _fields(_definitions()[spec["$ref"].rsplit("/", 1)[1]])
    found = dict(spec.get("properties", {}))
    for branch in spec.get("oneOf", []):
        found.update(_fields(branch))
    return found


def _numbers(value: Any, unit: Any, system: UnitSystem, given: str) -> Any:
    if isinstance(value, (list, tuple)):
        columns = isinstance(unit, list) and not any(isinstance(v, (list, tuple)) for v in value)
        units = unit if columns else [unit] * len(value)
        if len(units) != len(value):
            return value
        return [_numbers(v, u, system, given) for v, u in zip(value, units)]
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        return value
    source, target = _pair(_fill(unit, given), system)
    return value if source == target else _call(_native.convert_units, float(value),
                                                source, target)


def _fill(unit: str, given: str) -> str:
    return unit.replace("given", given)


@lru_cache(maxsize=None)
def _pair(unit: str, system: UnitSystem) -> tuple[str, str]:
    """La unidad que ocupa el lugar de una del SI en un sistema, y la del SI.

    Las de calor, con W o J, son iguales en todos, como en los resultados."""
    if unit[0] in "WJ":
        return unit, unit
    names = table(system)
    own = {"N": names["force"], "m": names["length"], "Pa": names["stress"],
           "kg": names["mass"]}
    return re.sub("[A-Za-z]+", lambda found: own.get(found[0], found[0]), unit), unit
