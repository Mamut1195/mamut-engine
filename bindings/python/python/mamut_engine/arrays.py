"""Proyección tabular de results/1; copia y etiquetas, sin cálculo físico."""
from __future__ import annotations

from dataclasses import dataclass
from importlib import import_module
import math
from typing import Any, cast

from . import _validation as checks
from .errors import MissingNumPyError, Unsupported
from .types import ResultsDocument

DOFS = ("Ux", "Uy", "Uz", "Rx", "Ry", "Rz")
DISPLACEMENT_UNITS = ("m", "m", "m", "rad", "rad", "rad")
FORCE_UNITS = ("N", "N", "N", "N*m", "N*m", "N*m")
LOCAL_FIELDS = ("N", "Vy", "Vz", "T", "My", "Mz")
SHELL_FIELDS = ("Nx", "Ny", "Nxy", "Mx", "My", "Mxy", "Vx", "Vy")
SHELL_UNITS = ("N/m",) * 3 + ("N*m/m",) * 3 + ("N/m",) * 2
# Orden publicado por los elementos de engine-api; no se infiere del ancho.
ELEMENT_DOFS = {
    "frame2d.euler_elastic": ("Ux", "Uy", "Rz"),
    "frame3d.euler_elastic": DOFS,
    "frame2d.winkler": ("Ux", "Uy", "Rz"),
    "frame2d.fiber": ("Ux", "Uy", "Rz"),
    "frame3d.fiber": DOFS,
    "frame3d.winkler": DOFS,
    "truss2d.linear": ("Ux", "Uy"),
    "truss3d.linear": ("Ux", "Uy", "Uz"),
}


@dataclass(frozen=True)
class ResultMatrix:
    """Tabla (filas, columnas), listas o ndarray f64 C con memoria propia.

    row_ids son enteros exactos, nunca índices ni floats. row_indices distingue
    estaciones del mismo miembro. dofs y units etiquetan cada columna; frame
    declara el sistema de referencia. values es Any para mantener NumPy opcional
    también al resolver anotaciones en runtime.
    """

    values: Any
    shape: tuple[int, int]
    row_ids: tuple[int, ...]
    row_indices: tuple[int, ...]
    dofs: tuple[str, ...]
    units: tuple[str, ...]
    frame: str


@dataclass(frozen=True)
class ResultBlock:
    """Tablas de una ubicación exacta de document, sin mezclar casos/modos."""

    path: tuple[str | int, ...]
    matrices: dict[str, ResultMatrix]


@dataclass(frozen=True)
class ArrayResults:
    """Export independiente; document conserva estado y todos los campos JSON.

    El estado textual, diagnósticos, identidades, conectividad, GDL activos,
    prescritos nullable, extremos y convergencia permanecen en document.
    """

    document: ResultsDocument
    blocks: tuple[ResultBlock, ...]

    @property
    def status(self) -> str:
        """Estado original, sin codificarlo como un número físico."""
        return self.document["status"]

    @property
    def partial(self) -> bool:
        """Mismo criterio de completitud que Results.partial."""
        return self.status not in ("ok", "warning")


def export(document: ResultsDocument, *, numpy: bool) -> ArrayResults:
    """Recibe una copia del snapshot; ninguna tabla referencia sus listas."""
    np: Any = None
    if numpy:
        try:
            np = import_module("numpy")
        except ModuleNotFoundError as exc:
            if exc.name != "numpy":
                raise
            raise MissingNumPyError(
                "Results.to_numpy requiere el extra mamut-engine[numpy]",
                code="PY-E-NUMPY",
            ) from exc

    def table(rows: list[list[float]], ids: list[int], indices: list[int],
              dofs: tuple[str, ...], units: tuple[str, ...], frame: str) -> ResultMatrix:
        if len(rows) != len(ids) or len(rows) != len(indices):
            raise checks.invalid("filas e identidades incompatibles")
        copied: list[list[float]] = []
        for row in rows:
            if len(row) != len(dofs):
                raise checks.invalid("shape de resultado incompatible con sus GDL")
            if any(isinstance(v, bool) or type(v) not in (int, float) for v in row):
                raise checks.invalid("se requieren valores f64 finitos")
            try:
                floats = [float(v) for v in row]
            except OverflowError:
                raise checks.invalid("valor no representable como f64 finito") from None
            if any(not math.isfinite(v) for v in floats):
                raise checks.invalid("se requieren valores f64 finitos")
            copied.append(floats)
        shape = (len(rows), len(dofs))
        values = (np.asarray(copied, dtype=np.float64, order="C")
                  .reshape(shape).copy(order="C")) if numpy else copied
        return ResultMatrix(values, shape, tuple(ids), tuple(indices), dofs, units, frame)

    identities = {m["id"]: m for m in document["members"]}
    node_ids = {n["id"] for n in document["nodes"]}
    shell_identities = {s["id"] for s in document.get("shells", [])}
    if (len(identities) != len(document["members"])
            or len(node_ids) != len(document["nodes"])):
        raise checks.invalid("IDs de identidad duplicados")
    blocks: list[ResultBlock] = []

    def end_labels(id: int) -> tuple[str, tuple[str, ...]]:
        """Tabla de las fuerzas de extremo de un elemento y sus columnas."""
        kind = identities[id]["element"]
        if kind in ELEMENT_DOFS:
            return kind, tuple(f"{end}.{dof}" for end in ("i", "j")
                               for dof in ELEMENT_DOFS[kind])
        if kind not in ("spring.linear", "spring.nonlinear", "isolator"):
            raise Unsupported(f"Etiquetas de elemento no soportadas: {kind}",
                              code="ENG-E-0013")
        labels = tuple(identities[id].get("end_dofs", []))
        if (not labels or any(label not in {f"{end}.{dof}"
                for end in ("i", "j") for dof in DOFS} for label in labels)):
            raise checks.invalid("resorte sin etiquetas locales válidas")
        # Resortes con distintos GDL o conexión requieren tablas distintas.
        return kind + "/" + "_".join(labels), labels

    def end_forces(rows: dict[int, list[list[float]]]) -> dict[str, ResultMatrix]:
        """Tablas de fuerzas de extremo, con las filas de cada elemento seguidas."""
        groups: dict[tuple[str, tuple[str, ...]], list[int]] = {}
        for id in rows:
            groups.setdefault(end_labels(id), []).append(id)
        return {f"end_forces_local/{name}": table(
            [row for id in ids for row in rows[id]], [id for id in ids for _ in rows[id]],
            [index for id in ids for index in range(len(rows[id]))], labels,
            tuple("N*m" if label.split(".", 1)[1].startswith("R") else "N" for label in labels),
            "local") for (name, labels), ids in groups.items()}

    def block(data: dict[str, Any], path: tuple[str | int, ...],
              *, modal: bool = False) -> None:
        nodes = data["nodes"]
        ids = [n["id"] for n in nodes]
        if len(set(ids)) != len(ids) or any(i not in node_ids for i in ids):
            raise checks.invalid("IDs nodales duplicados o sin identidad")
        indices = [0] * len(ids)
        units = (("kg^-1/2",) * 3 + ("m^-1*kg^-1/2",) * 3
                 if modal else DISPLACEMENT_UNITS)
        matrices = {
            "displacements": table([n["displacements"] for n in nodes], ids, indices,
                                   DOFS, units, "global"),
            "reactions": table([n["reactions"] for n in nodes], ids, indices,
                               DOFS, FORCE_UNITS, "global"),
        }
        members = data.get("members", [])
        seen: set[int] = set()
        station_rows: list[list[float]] = []
        positions: list[list[float]] = []
        station_ids: list[int] = []
        station_indices: list[int] = []
        for member in members:
            mid = member["id"]
            if mid in seen or mid not in identities:
                raise checks.invalid("ID de elemento duplicado o sin identidad")
            seen.add(mid)
            for index, station in enumerate(member["stations"]):
                station_ids.append(mid)
                station_indices.append(index)
                station_rows.append(station["forces_local"])
                positions.append([station["position"]])
        matrices.update(end_forces({m["id"]: [m["end_forces_local"]] for m in members}))
        if "members" in data:
            matrices["forces_local"] = table(station_rows, station_ids, station_indices,
                                             LOCAL_FIELDS, FORCE_UNITS, "local")
            matrices["positions"] = table(positions, station_ids, station_indices,
                                          ("x/L",), ("1",), "local")
        if any("sections" in member for member in members):
            # row_indices: las siete secciones calculadas de cada barra de fibras.
            states = [(m["id"], index, s) for m in members
                      for index, s in enumerate(m.get("sections", []))]
            space = any("moment_y" in s for _, _, s in states)
            both = ("curvature_y", "moment_y") if space else ()
            matrices["fiber_sections"] = table(
                [[s["position"], s["axial_strain"], s["curvature"], s["axial_force"],
                  s["moment"], *(s[key] for key in both)] for _, _, s in states],
                [i for i, _, _ in states], [index for _, index, _ in states],
                ("x/L", "axial_strain", "curvature", "N", "Mz",
                 *(("curvature_y", "My") if space else ())),
                ("1", "1", "1/m", "N", "N*m", *(("1/m", "N*m") if space else ())), "local")
        if "shells" in data:
            # row_indices: 0 es el centro y los demás las esquinas, en el orden de los nudos.
            points = [(shell["id"], index, point) for shell in data["shells"]
                      for index, point in enumerate(shell["points"])]
            shell_ids = [i for i, _, _ in points]
            if any(i not in shell_identities for i in shell_ids):
                raise checks.invalid("ID de lámina sin identidad")
            shell_indices = [index for _, index, _ in points]
            matrices["shell_resultants"] = table(
                [p["resultants"] for _, _, p in points], shell_ids, shell_indices,
                SHELL_FIELDS, SHELL_UNITS, "local")
            matrices["shell_positions"] = table(
                [p["position"] for _, _, p in points], shell_ids, shell_indices,
                ("r", "s"), ("1", "1"), "natural")
        blocks.append(ResultBlock(path, matrices))

    raw = cast(dict[str, Any], document)
    for index, case in enumerate(raw["cases"]):
        block(case, ("cases", index))
    for index, combination in enumerate(raw["combinations"]):
        block(combination["results"], ("combinations", index, "results"))
    for index, mode in enumerate(raw["modes"]):
        block({"nodes": mode["shape"]}, ("modes", index, "shape"), modal=True)
        for response_index, response in enumerate(mode["spectrum_responses"]):
            block(response, ("modes", index, "spectrum_responses", response_index))
    for index, envelope in enumerate(raw["envelopes"]):
        block(envelope, ("envelopes", index))
    for index, combination in enumerate(raw.get("seismic_combinations", [])):
        for side in ("maximum", "minimum"):
            block(combination[side], ("seismic_combinations", index, side))
    buckling = raw.get("buckling")
    if buckling:
        for index, mode in enumerate(buckling["modes"]):
            block({"nodes": mode["shape"]}, ("buckling", "modes", index, "shape"))
    history = raw.get("time_history")
    if history:
        # row_indices es el paso; las filas de cada nudo o barra van seguidas.
        shear = history["base_shear"]
        nodes = history["nodes"]
        ids = [node["id"] for node in nodes for _ in node["displacements"]]
        steps = [step for node in nodes for step in range(len(node["displacements"]))]
        blocks.append(ResultBlock(("time_history",), {
            "base_shear": table(shear, [0] * len(shear), list(range(len(shear))),
                                ("Fx", "Fy", "Fz"), ("N",) * 3, "global"),
            "displacements": table([row for node in nodes for row in node["displacements"]],
                                   ids, steps, DOFS, DISPLACEMENT_UNITS, "global"),
            "accelerations": table([row for node in nodes for row in node["accelerations"]],
                                   ids, steps, DOFS, ("m/s^2",) * 3 + ("rad/s^2",) * 3,
                                   "global"),
            **end_forces({m["id"]: m["end_forces_local"] for m in history["members"]}),
        }))
    curve = raw.get("pushover")
    if curve:
        steps = curve["steps"]
        turns = curve["control"].get("dof", "U")[0] == "R"
        blocks.append(ResultBlock(("pushover",), {"curve": table(
            [[s["displacement"], s["load_factor"], s["lateral_force"]] for s in steps],
            [curve["control"]["node"]] * len(steps), list(range(len(steps))),
            ("displacement", "load_factor", "lateral_force"),
            ("rad", "1", "N*m") if turns else ("m", "1", "N"), "global")}))
    return ArrayResults(document, tuple(blocks))
