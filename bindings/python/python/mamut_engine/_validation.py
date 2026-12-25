"""Validación estructural previa al FFI; no contiene física ni solver."""
from __future__ import annotations

from collections.abc import Callable
import json
import math
import operator
import re
from typing import Any, TypeAlias, cast

from .errors import InvalidInputError, Unsupported
from .types import JSONDocument, JSONValue

MAX_BYTES = 64 * 1024 * 1024
MAX_LOADS = 200_000  # el mayor límite de un array; Rust aplica el de cada uno
MAX_SAFE_INTEGER = 2**53 - 1


def invalid(message: str, path: str = "$") -> InvalidInputError:
    return InvalidInputError(f"{path}: {message}", details={"path": path})


# Ruta como (padre, sufijo): el texto solo se arma si hay un error.
_Path: TypeAlias = "str | tuple[_Path, str | int]"


def _render(path: _Path) -> str:
    parts: list[str] = []
    while not isinstance(path, str):
        path, key = path
        parts.append(f"[{key}]" if isinstance(key, int) else f".{key}")
    return path + "".join(reversed(parts))


def _pairs(pairs: list[tuple[str, JSONValue]]) -> JSONDocument:
    result: JSONDocument = {}
    for key, value in pairs:
        if key in result:
            raise invalid(f"clave duplicada: {key}")
        result[key] = value
    return result


def _constant(value: str) -> None:
    raise invalid(f"literal no finito: {value}")


def check_tree(value: Any, path: _Path = "$", depth: int = 0, *, bounded: bool = True) -> None:
    """Rechaza ciclos/profundidad, no-JSON, enteros fuera de rango y NaN/Inf."""
    kind = type(value)
    if kind is dict or kind is list:
        if bounded and depth >= 64:
            raise invalid("profundidad máxima 64", _render(path))
        if bounded and kind is list and len(value) > MAX_LOADS:
            raise invalid(f"máximo {MAX_LOADS} elementos por array", _render(path))
        for key, child in value.items() if kind is dict else enumerate(value):
            if kind is dict and type(key) is not str:
                raise invalid("las claves deben ser str", _render(path))
            # Los valores más frecuentes se resuelven aquí, sin otra llamada.
            leaf = type(child)
            if leaf is str or (leaf is float and math.isfinite(child)):
                continue
            check_tree(child, (path, key), depth + 1, bounded=bounded)
    elif kind is float:
        if not math.isfinite(value):
            raise invalid("se requiere número finito", _render(path))
    elif kind is int:
        if bounded and not -MAX_SAFE_INTEGER <= value <= MAX_SAFE_INTEGER:
            raise invalid("entero fuera del rango seguro JCS: |n| <= 9007199254740991 (2^53-1)",
                          _render(path))
    elif value is not None and kind is not bool and kind is not str:
        raise invalid("se requiere un valor JSON (sin coerciones)", _render(path))


def parse(source: str, *, bounded: bool = True) -> JSONDocument:
    if not isinstance(source, str):
        raise invalid("se requiere JSON str")
    try:
        if bounded and len(source.encode("utf-8")) > MAX_BYTES:
            raise invalid("máximo 64 MiB de entrada")
        value = json.loads(source, object_pairs_hook=_pairs, parse_constant=_constant)
        check_tree(value, bounded=bounded)
    except (ValueError, RecursionError, UnicodeError) as err:
        raise invalid(str(err)) from None
    if not isinstance(value, dict):
        raise invalid("la raíz debe ser un objeto")
    return cast(JSONDocument, value)


def dumps(value: object) -> str:
    check_tree(value)
    try:
        result = json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
        if len(result.encode("utf-8")) > MAX_BYTES:
            raise invalid("máximo 64 MiB de entrada")
        return result
    except (ValueError, UnicodeError) as err:
        raise invalid(str(err)) from None


def contract(value: JSONDocument, expected: str) -> None:
    if "schema" not in value or not isinstance(value["schema"], str):
        raise invalid("schema debe ser str")
    if value["schema"] != expected:
        raise Unsupported(f"Contrato no soportado: {value['schema']}", code="ENG-E-0009")


_TYPES: dict[str, tuple[type, ...]] = {
    "object": (dict,), "array": (list,), "string": (str,), "integer": (int,),
    "number": (int, float), "boolean": (bool,), "null": (type(None),),
}
class _Check:
    """Comprobación de un schema: los tipos que admite y los demás pasos."""

    __slots__ = ("kind", "types", "steps", "plain")

    def fill(self, spec: dict[str, Any], steps: list[_Step]) -> None:
        self.kind = spec.get("type")
        names = [self.kind] if isinstance(self.kind, str) else self.kind or []
        # type() exacto: bool no se acepta como entero.
        self.types = frozenset(kind for name in names for kind in _TYPES[name])
        self.steps = steps
        # Un valor de estos tipos no necesita nada más; quien lo contiene lo ve sin llamar.
        self.plain = frozenset() if steps else self.types

    def __call__(self, value: Any, path: _Path) -> None:
        if self.types and type(value) not in self.types:
            raise invalid(f"tipo requerido: {self.kind}", _render(path))
        for step in self.steps:
            step(value, path)


_Step: TypeAlias = Callable[[Any, _Path], None]


def structure(root: dict[str, Any], *, extensions: bool = False) -> _Check:
    """Comprobador de un schema propio: subconjunto estructural, sin referencias externas.

    La versión instalada publica la forma de los argumentos, de modo que los
    campos opcionales nuevos no requieren otra lista rígida en la fachada. Leer
    el schema una sola vez evita interpretarlo en cada valor del documento.
    """
    shared: dict[str, _Check] = {}

    def names(spec: dict[str, Any]) -> dict[str, Any]:
        """Campos con un valor fijo, que dicen qué variante es, como method o kind."""
        while "$ref" in spec:
            spec = root["$defs"][spec["$ref"].rsplit("/", 1)[1]]
        return {key: field["const"] for key, field in spec.get("properties", {}).items()
                if "const" in field}

    def compiled(spec: dict[str, Any]) -> _Check:
        name = None
        while "$ref" in spec:
            name = spec["$ref"].rsplit("/", 1)[1]
            if name in shared:
                return shared[name]
            spec = root["$defs"][name]
        check = _Check()
        if name is not None:
            # Registrada antes de rellenarla: una definición puede contenerse a sí misma.
            shared[name] = check
        if "oneOf" in spec:
            check.fill({}, [_one_of([(compiled(branch), names(branch))
                                     for branch in spec["oneOf"]])])
        else:
            steps = (_limits(spec), _array(spec, compiled), _object(spec, compiled, extensions))
            check.fill(spec, [step for step in steps if step is not None])
        return check

    return compiled(root)


def _one_of(branches: list[tuple[_Check, dict[str, Any]]]) -> _Step:
    def check(value: Any, path: _Path) -> None:
        for branch, _ in branches:
            try:
                return branch(value, path)
            except InvalidInputError:
                pass
        for branch, names in branches:
            if names and type(value) is dict and all(
                    value.get(key) == name for key, name in names.items()):
                # Es esta variante: su error dice qué campo falla.
                return branch(value, path)
        raise invalid("ninguna variante del contrato coincide", _render(path))
    return check


def _limits(spec: dict[str, Any]) -> _Step | None:
    """Valores permitidos, cotas y patrón de un valor sin hijos."""
    limits = [(key, spec[key], fails) for key, fails in (
        ("minimum", operator.lt), ("maximum", operator.gt),
        ("exclusiveMinimum", operator.le), ("exclusiveMaximum", operator.ge)) if key in spec]
    if not limits and not spec.keys() & {"const", "enum", "pattern"}:
        return None
    pattern = re.compile(spec["pattern"]) if "pattern" in spec else None

    def check(value: Any, path: _Path) -> None:
        if "const" in spec and value != spec["const"]:
            raise invalid(f"valor requerido: {spec['const']}", _render(path))
        if "enum" in spec and value not in spec["enum"]:
            raise invalid(f"valor fuera de {spec['enum']}", _render(path))
        if type(value) in (int, float):
            for name, limit, fails in limits:
                if fails(value, limit):
                    raise invalid(f"límite {name}: {limit}", _render(path))
        elif pattern is not None and type(value) is str and pattern.search(value) is None:
            raise invalid("texto fuera del patrón del contrato", _render(path))
    return check


def _array(spec: dict[str, Any], compiled: Callable[[dict[str, Any]], _Check]) -> _Step | None:
    if not spec.keys() & {"minItems", "maxItems", "prefixItems", "items"}:
        return None
    least, most = spec.get("minItems", 0), spec.get("maxItems", math.inf)
    prefix = [compiled(item) for item in spec.get("prefixItems", [])]
    rest = compiled(spec["items"]) if isinstance(spec.get("items"), dict) else None

    def check(value: Any, path: _Path) -> None:
        if type(value) is not list:
            return
        if not least <= len(value) <= most:
            raise invalid("tamaño de array fuera del contrato", _render(path))
        for i, item in enumerate(value):
            item_check = prefix[i] if i < len(prefix) else rest
            if item_check is not None and type(item) not in item_check.plain:
                item_check(item, (path, i))
    return check


def _object(spec: dict[str, Any], compiled: Callable[[dict[str, Any]], _Check],
            extensions: bool) -> _Step | None:
    closed = spec.get("additionalProperties") is False and not extensions
    if not closed and not spec.keys() & {"required", "properties", "allOf"}:
        return None
    required = spec.get("required", [])
    props = {key: compiled(child) for key, child in spec.get("properties", {}).items()}
    branches = [({key: s.get("const") for key, s in
                  branch.get("if", {}).get("properties", {}).items()},
                 compiled(branch.get("then", {}))) for branch in spec.get("allOf", [])]

    def check(value: Any, path: _Path) -> None:
        if type(value) is not dict:
            return
        for key in required:
            if key not in value:
                raise invalid(f"falta campo requerido: {key}", _render(path))
        for key, child in value.items():
            child_check = props.get(key)
            if child_check is not None:
                if type(child) not in child_check.plain:
                    child_check(child, (path, key))
            elif closed:
                raise invalid(f"campo desconocido: {key}", _render(path))
        for condition, then in branches:
            if all(value.get(key) == const for key, const in condition.items()):
                then(value, path)
    return check
