"""Lectura de los resultados del método solids, en las unidades de los resultados.

Los nudos y las celdas se cuentan desde 0, en el orden de la malla. Los vectores tienen los ejes del
dominio: dos en el plano y tres en el espacio."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Sequence

from .types import (
    ResultSolid_flow, ResultSolid_heat_run, ResultSolid_reduction, ResultSolid_stage,
    ResultSolid_stress_peak, ResultSolids_result,
)
from .units import Quantity
from .views import _View

Vector = tuple[float, ...]


@dataclass(frozen=True)
class SolidMesh:
    """Malla que el motor hizo con los bloques."""

    nodes: list[Vector]
    cells: list[list[int]]


@dataclass(frozen=True)
class SolidGradient:
    """Mayor gradiente de los puntos de integración, sin unidades, con su celda y su sitio."""

    gradient: float
    cell: int
    position: Vector


@dataclass(frozen=True)
class SolidFlowPoint:
    """Punto de integración. velocity: la de Darcy, longitud por segundo."""

    cell: int
    position: Vector
    gradient: Vector
    velocity: Vector


@dataclass(frozen=True)
class SolidFlow:
    """Filtración. heads y pore_pressures: en cada nudo. discharges: agua que entra por cada sitio,
    volumen por segundo; negativa si sale. Un nudo de dos sitios cuenta en los dos.
    free_surface: puntos sin orden."""

    flow: str
    heads: list[float]
    pore_pressures: list[float]
    discharges: dict[str, float]
    largest_gradient: SolidGradient
    free_surface: list[Vector]
    points: list[SolidFlowPoint]


@dataclass(frozen=True)
class SolidHeatPoint:
    """Punto de integración. gradient: K/m, y flux: W/m², en todos los sistemas."""

    cell: int
    position: Vector
    gradient: Vector
    flux: Vector


@dataclass(frozen=True)
class SolidHeatState:
    """Temperatura de cada nudo, en los grados de la entrada, al final de un intervalo; interval y
    time (s) son None en un cálculo permanente."""

    temperatures: list[float]
    interval: str | None
    time: float | None
    points: list[SolidHeatPoint]


@dataclass(frozen=True)
class SolidHeatPeak:
    """Temperatura más alta de todos los pasos, su nudo y su momento, s."""

    temperature: float
    node: int
    time: float


@dataclass(frozen=True)
class SolidHeatRun:
    """Cálculo de calor. largest: None si es permanente."""

    run: str
    states: list[SolidHeatState]
    largest: SolidHeatPeak | None


@dataclass(frozen=True)
class SolidStressPeak:
    """Mayor tensión principal, sin signo."""

    stress: float
    node: int
    material: str


@dataclass(frozen=True)
class SolidStressPoint:
    """Punto de integración: tensión efectiva, como en SolidStage.stresses, y deformación plástica."""

    cell: int
    position: Vector
    stress: Vector
    plastic_strain: float


@dataclass(frozen=True)
class SolidStage:
    """Etapa de cargas. reached: parte de su cambio de carga con equilibrio; si es menor que 1, los
    resultados son los de esa carga. reason: por qué no hay resultados.

    stresses: por material y nudo, la tensión efectiva suavizada, positiva en tracción: xx, yy, zz, xy
    y, en el espacio, yz y zx. principal: las tres tensiones principales en esos nudos, de la mayor a
    la menor; en el plano, una de ellas es zz. stress_error: su error relativo estimado; worst_cell: la celda que más
    aporta. reactions: del terreno sobre cada apoyo, en el orden dado. plastic_strains: la mayor de
    cada celda; vacía si nada plastifica."""

    stage: str
    reached: float
    reason: str | None
    displacements: list[Vector]
    reactions: list[tuple[str, Vector]]
    total_reaction: Vector
    stresses: dict[str, dict[int, Vector]]
    principal: dict[str, dict[int, Vector]]
    stress_error: float | None
    worst_cell: int | None
    largest_tension: SolidStressPeak | None
    largest_compression: SolidStressPeak | None
    plastic_strains: list[float]
    points: list[SolidStressPoint]


@dataclass(frozen=True)
class SolidTrial:
    """Factor probado: reached es la parte de las cargas con equilibrio."""

    factor: float
    reached: float
    largest_displacement: float


@dataclass(frozen=True)
class SolidReduction:
    """Factor de seguridad: el mayor con equilibrio. collapse: el menor sin él; None si el cuerpo
    resiste hasta el mayor pedido. displacements y plastic_strains dibujan el mecanismo."""

    stage: str
    factor: float
    collapse: float | None
    trials: list[SolidTrial]
    displacements: list[Vector]
    plastic_strains: list[float]


class Solids(_View[ResultSolids_result]):
    """Resultados de solids."""

    __slots__ = ()

    def _vector(self, values: Sequence[float], quantity: Quantity) -> Vector:
        return tuple(self._value(v, quantity) for v in values)

    def _vectors(self, rows: Sequence[Sequence[float]], quantity: Quantity) -> list[Vector]:
        return [self._vector(row, quantity) for row in rows]

    @property
    def mesh(self) -> SolidMesh | None:
        """Malla de los bloques; None si la entrada lista sus nudos."""
        mesh = self.data.get("mesh")
        if mesh is None:
            return None
        return SolidMesh(self._vectors(mesh["nodes"], "length"), mesh["cells"])

    def _flow(self, f: ResultSolid_flow) -> SolidFlow:
        steepest = f["largest_gradient"]
        volume = self._value(self._value(self._value(1.0, "length"), "length"), "length")
        return SolidFlow(
            f["flow"], list(self._vector(f["heads"], "length")),
            list(self._vector(f["pore_pressures"], "stress")),
            {d["place"]: d["inflow"] * volume for d in f["discharges"]},
            SolidGradient(steepest["gradient"], steepest["cell"],
                          self._vector(steepest["position"], "length")),
            self._vectors(f.get("free_surface", []), "length"),
            [SolidFlowPoint(p["cell"], self._vector(p["position"], "length"),
                            tuple(p["gradient"]), self._vector(p["velocity"], "length"))
             for p in f.get("points", [])])

    @property
    def seepage(self) -> list[SolidFlow]:
        """Filtraciones, en el orden pedido."""
        return [self._flow(f) for f in self.data.get("seepage", [])]

    def _run(self, r: ResultSolid_heat_run) -> SolidHeatRun:
        states = [SolidHeatState(
            s["temperatures"], s.get("interval"), s.get("time"),
            [SolidHeatPoint(p["cell"], self._vector(p["position"], "length"),
                            tuple(p["gradient"]), tuple(p["flux"])) for p in s.get("points", [])])
            for s in r["states"]]
        peak = r.get("largest")
        return SolidHeatRun(r["run"], states, None if peak is None else SolidHeatPeak(
            peak["temperature"], peak["node"], peak["time"]))

    @property
    def heat(self) -> list[SolidHeatRun]:
        """Cálculos de calor, en el orden pedido."""
        return [self._run(r) for r in self.data.get("heat", [])]

    def _peak(self, peak: ResultSolid_stress_peak | None) -> SolidStressPeak | None:
        if peak is None:
            return None
        return SolidStressPeak(self._value(peak["stress"], "stress"), peak["node"],
                               peak["material"])

    def _stage(self, s: ResultSolid_stage) -> SolidStage:
        stresses = {m["material"]: dict(zip(m["nodes"], self._vectors(m["stresses"], "stress")))
                    for m in s.get("stresses", [])}
        principal = {m["material"]: dict(zip(m["nodes"], self._vectors(m["principal"], "stress")))
                     for m in s.get("stresses", [])}
        return SolidStage(
            s["stage"], s["reached"], s.get("reason"),
            self._vectors(s.get("displacements", []), "length"),
            [(r["place"], self._vector(r["force"], "force")) for r in s.get("reactions", [])],
            self._vector(s.get("total_reaction", []), "force"), stresses, principal,
            s.get("stress_error"), s.get("worst_cell"), self._peak(s.get("largest_tension")),
            self._peak(s.get("largest_compression")), s.get("plastic_strains", []),
            [SolidStressPoint(p["cell"], self._vector(p["position"], "length"),
                              self._vector(p["stress"], "stress"), p["plastic_strain"])
             for p in s.get("points", [])])

    @property
    def stages(self) -> list[SolidStage]:
        """Etapas de cargas, en el orden pedido."""
        return [self._stage(s) for s in self.data.get("stages", [])]

    def _reduction(self, r: ResultSolid_reduction) -> SolidReduction:
        trials = [SolidTrial(t["factor"], t["reached"],
                             self._value(t["largest_displacement"], "length"))
                  for t in r["trials"]]
        return SolidReduction(r["stage"], r["factor"], r.get("collapse"), trials,
                              self._vectors(r["displacements"], "length"), r["plastic_strains"])

    @property
    def strength_reductions(self) -> list[SolidReduction]:
        """Factores de seguridad, en el orden pedido."""
        return [self._reduction(r) for r in self.data.get("strength_reductions", [])]
