"""Resistencia de secciones de hormigón armado de cualquier forma, con axil y dos momentos.

El motor no conoce ninguna norma: las curvas de los materiales, los límites de deformación y
los factores los da quien llama. Las fuerzas son (N, My, Mz), con tracción positiva y los ejes
locales de la barra, como en MemberResults.concurrent. No convierte unidades: use las de una
misma fila de units, por ejemplo m, kN, kPa y kN·m.

    from mamut_engine import sections
    column = sections.ConcreteSection(
        sections.rectangle(width=0.4, height=0.6),
        sections.rectangle_bars(width=0.4, height=0.6, cover=0.06,
                                along_width=3, along_height=4, area=500e-6),
        concrete=sections.concrete_block(stress=25e6, depth_ratio=0.8),
        steel=sections.steel(E=200e9, fy=420e6),
        crushing=0.003)
    column.utilization((-1.5e6, 60e3, 150e3))  # hasta 1, resiste
"""
from __future__ import annotations

from dataclasses import dataclass, field
from typing import Iterable, Sequence

from . import _native
from .facade import _call

Force = tuple[float, float, float]


@dataclass(frozen=True)
class Bar:
    """Barra de armadura: área y posición en los ejes locales y, z."""

    area: float
    y: float
    z: float


@dataclass(frozen=True)
class Properties:
    """Propiedades del hormigón bruto, sin barras.

    iy es la integral de z² e iz la de y², respecto al centroide (y, z). principal son los
    momentos de inercia mayor y menor; angle va de y hacia z, en rad, hasta el eje de menor
    inercia."""

    area: float
    centroid: tuple[float, float]
    iy: float
    iz: float
    iyz: float
    principal: tuple[float, float]
    angle: float


@dataclass(frozen=True)
class StrengthPoint:
    """Punto de la superficie de resistencia.

    force: (N, My, Mz) ya con factor. angle: dirección de la cara más comprimida, de +y hacia
    +z, en rad. face_strain: deformación de esa cara, negativa en compresión. bar_strain: la de
    la barra más lejana a ella, positiva en tracción. capped: manda el tope de compresión."""

    force: Force
    factor: float
    angle: float
    face_strain: float
    bar_strain: float
    capped: bool


@dataclass(frozen=True)
class Concrete:
    """Curva del hormigón comprimido; se crea con concrete_block, _parabola o _points."""

    kind: str
    values: tuple[tuple[float, float], ...]


@dataclass(frozen=True)
class Steel:
    """Curva del acero, igual en tracción y compresión: puntos (deformación, tensión)."""

    points: tuple[tuple[float, float], ...]


class Shape:
    """Contorno de hormigón, con huecos; se crea con rectangle, circle o polygon."""

    def __init__(self, native: _native.SectionShape) -> None:
        self._native = native

    def with_hole(self, points: Iterable[Sequence[float]]) -> Shape:
        """La misma forma con un hueco de vértices (y, z)."""
        return Shape(_call(self._native.with_hole, _pairs(points)))

    def centered(self) -> Shape:
        """La misma forma con el origen en su centroide, donde el análisis pone la barra."""
        return Shape(self._native.centered())

    def contains(self, y: float, z: float) -> bool:
        """Si un punto está en el hormigón."""
        return self._native.contains(y, z)

    @property
    def properties(self) -> Properties:
        """Área, centroide y momentos de inercia."""
        area, (y, z), iy, iz, iyz, (large, small), angle = self._native.properties()
        return Properties(area, (y, z), iy, iz, iyz, (large, small), angle)


def _pairs(points: Iterable[Sequence[float]]) -> list[tuple[float, float]]:
    return [(float(a), float(b)) for a, b in points]


def polygon(points: Iterable[Sequence[float]]) -> Shape:
    """Contorno por sus vértices (y, z), en cualquier sentido y sin repetir el primero."""
    return Shape(_call(_native.section_polygon, _pairs(points)))


def rectangle(*, width: float, height: float) -> Shape:
    """Rectángulo centrado: width a lo largo de z y height a lo largo de y."""
    return Shape(_call(_native.section_rectangle, width, height))


def circle(diameter: float) -> Shape:
    """Círculo centrado, como polígono de 64 lados con la misma área."""
    return Shape(_call(_native.section_circle, diameter))


def rectangle_bars(*, width: float, height: float, cover: float, along_width: int,
                   along_height: int, area: float) -> list[Bar]:
    """Barras iguales junto a las cuatro caras de un rectángulo centrado.

    cover va de la cara al centro de la barra; along_width y along_height cuentan las barras
    de cada cara con sus esquinas."""
    found = _call(_native.bars_rectangle, (width, height), cover,
                  (along_width, along_height), area)
    return [Bar(*bar) for bar in found]


def circle_bars(*, radius: float, count: int, area: float) -> list[Bar]:
    """Barras iguales en un círculo centrado; radius llega al centro de las barras."""
    return [Bar(*bar) for bar in _call(_native.bars_circle, radius, count, area)]


def concrete_block(*, stress: float, depth_ratio: float) -> Concrete:
    """Tensión constante en depth_ratio veces la profundidad del eje neutro."""
    return Concrete("block", ((stress, depth_ratio),))


def concrete_parabola(*, strength: float, peak_strain: float,
                      exponent: float = 2.0) -> Concrete:
    """strength (1 − (1 − ε/peak_strain)^exponent) hasta peak_strain; después, constante."""
    return Concrete("parabola", ((strength, peak_strain), (exponent, 0.0)))


def concrete_points(points: Iterable[Sequence[float]]) -> Concrete:
    """Rectas por (deformación, tensión), positivas en compresión, desde el origen."""
    return Concrete("points", tuple(_pairs(points)))


def steel(*, E: float, fy: float) -> Steel:
    """Acero elástico hasta fy y después constante."""
    return Steel(((fy / E, fy),))


def steel_points(points: Iterable[Sequence[float]]) -> Steel:
    """Rectas por (deformación, tensión), positivas, desde el origen."""
    return Steel(tuple(_pairs(points)))


@dataclass(frozen=True)
class ConcreteSection:
    """Sección de hormigón armado que da su resistencia.

    crushing: deformación de la cara más comprimida al agotarse, positiva.
    uniform: la de compresión uniforme, si la norma da otra menor.
    steel_limit: la máxima de la barra más traccionada, si la norma la limita.
    factors: pares (deformación de la barra más traccionada, factor) para normas que reducen
    la sección; las que reducen cada material pasan curvas ya reducidas y lo dejan vacío.
    compression_cap: parte de la compresión pura reducida que se puede usar."""

    shape: Shape
    bars: Sequence[Bar]
    concrete: Concrete
    steel: Steel
    crushing: float
    uniform: float | None = None
    steel_limit: float | None = None
    factors: Sequence[tuple[float, float]] = ()
    compression_cap: float = 1.0
    _native: _native.SectionCapacity = field(init=False, repr=False, compare=False)

    def __post_init__(self) -> None:
        native = _call(
            _native.SectionCapacity, self.shape._native,
            [(bar.area, bar.y, bar.z) for bar in self.bars],
            (self.concrete.kind, list(self.concrete.values)), list(self.steel.points),
            (self.crushing, self.uniform, self.steel_limit),
            _pairs(self.factors) or [(0.0, 1.0)], self.compression_cap)
        object.__setattr__(self, "_native", native)

    @property
    def pure_compression(self) -> float:
        """Axil máximo de compresión, negativo, con factor y tope."""
        return self._native.pure_compression

    @property
    def pure_tension(self) -> float:
        """Axil máximo de tracción, con factor."""
        return self._native.pure_tension

    def utilization(self, demand: Sequence[float]) -> float:
        """Demanda entre resistencia si N, My y Mz crecen juntos; hasta 1, resiste."""
        return self.utilizations([demand])[0]

    def utilizations(self, demands: Iterable[Sequence[float]]) -> list[float]:
        """utilization de muchas demandas, más rápido que una a una."""
        return _call(self._native.utilizations, [_force(d) for d in demands])

    def strength_along(self, demand: Sequence[float]) -> StrengthPoint | None:
        """Resistencia al crecer la demanda en proporción; None si la demanda es cero."""
        return _point(_call(self._native.strength_along, _force(demand)))

    def moment_strength(self, axial: float,
                        direction: Sequence[float]) -> StrengthPoint | None:
        """Momento resistente en la dirección (My, Mz) con un axil fijo.

        None si la sección no resiste ese axil, o solo con momento en otra dirección."""
        my, mz = direction
        return _point(_call(self._native.moment_strength, axial, [float(my), float(mz)]))

    def curve(self, angle: float, points: int = 61) -> list[StrengthPoint]:
        """Diagrama de interacción con la cara comprimida en angle, de tracción a compresión.

        0 comprime la cara +y y da Mz positivo; π/2 comprime la cara +z y da My negativo."""
        return [StrengthPoint(*p) for p in _call(self._native.curve, angle, points)]


def _force(values: Sequence[float]) -> list[float]:
    n, my, mz = values
    return [float(n), float(my), float(mz)]


def _point(values: tuple[Force, float, float, float, float, bool] | None) -> (
        StrengthPoint | None):
    return None if values is None else StrengthPoint(*values)
