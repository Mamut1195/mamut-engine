"""Secciones de hormigón armado de cualquier forma: resistencia y estado de servicio.

El motor no conoce ninguna norma: las curvas de los materiales, los límites de deformación y
los factores los da quien llama. Las fuerzas son (N, My, Mz), con tracción positiva y los ejes
locales de la barra, como en MemberResults.concurrent. No convierte unidades: use las de una
misma fila de units, por ejemplo m, kN, kPa y kN·m.

    from mamut_engine import sections
    size = {"width": 0.4, "height": 0.6}
    column = sections.Section(
        sections.rectangle(**size), sections.concrete_block(stress=25e6, depth_ratio=0.8),
    ).with_bars(
        sections.rectangle_bars(**size, cover=0.06, along_width=3, along_height=4, area=500e-6),
        sections.steel(E=200e9, fy=420e6))
    column.strength(crushing=0.003).utilization((-1.5e6, 60e3, 150e3))  # hasta 1, resiste

Otra llamada a with_bars añade barras de otro acero, y with_region pone otro hormigón en una
parte. Cortante y torsión están en mamut_engine.shear; flechas y esbeltez de la barra entera, en
mamut_engine.member.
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
class BalancedSteel:
    """Barras adheridas y traccionadas de un estado equilibrado.

    area: la que tienen. depth: del hormigón más comprimido a su centroide. effective_area: la
    del hormigón hasta ahí; b·d en un rectángulo. balanced_area: la que, en los mismos sitios,
    equilibra el hormigón, las demás barras y el axil; con más, el hormigón se agota antes de
    que fluya la más lejana. None si la compresión es tan grande que no la equilibra ninguna.
    concrete_area: la que equilibra solo el hormigón, como con barras solo en tracción."""

    area: float
    depth: float
    effective_area: float
    balanced_area: float | None
    concrete_area: float

    @property
    def ratio(self) -> float:
        """Cuantía que tiene la sección."""
        return self.area / self.effective_area

    @property
    def balanced_ratio(self) -> float | None:
        """Cuantía equilibrada, con el axil y las demás barras."""
        return None if self.balanced_area is None else self.balanced_area / self.effective_area

    @property
    def concrete_ratio(self) -> float:
        """Cuantía equilibrada de la sección con barras solo en tracción y sin axil."""
        return self.concrete_area / self.effective_area


@dataclass(frozen=True)
class Balanced:
    """El hormigón se agota cuando fluye el acero más lejano.

    point: punto de la resistencia con las barras que hay. neutral_axis: profundidad de la fibra
    neutra desde el hormigón más comprimido. steel: None con perfiles."""

    point: StrengthPoint
    neutral_axis: float
    steel: BalancedSteel | None


@dataclass(frozen=True)
class Concrete:
    """Curva del hormigón comprimido; se crea con las funciones concrete_."""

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


def concrete_linear(E: float) -> Concrete:
    """Hormigón elástico sin tracción, para cargas de servicio."""
    return Concrete("points", ((1.0, E),))


def concrete_points(points: Iterable[Sequence[float]]) -> Concrete:
    """Rectas por (deformación, tensión), positivas en compresión, desde el origen."""
    return Concrete("points", tuple(_pairs(points)))


@dataclass(frozen=True)
class Hoops:
    """Estribos que confinan un núcleo; se crean con round_hoops o rectangular_hoops.

    pressures: presión efectiva sobre el núcleo a lo largo de y y de z."""

    pressures: tuple[float, float]


def round_hoops(*, diameter: float, area: float, spacing: float, clear_spacing: float,
                fy: float, longitudinal_area: float, spiral: bool = False) -> Hoops:
    """Aros circulares, o una espiral, medidos entre ejes; area es la de la barra.

    spacing y clear_spacing: separación a lo largo de la barra, entre ejes y libre.
    longitudinal_area: área de las barras longitudinales."""
    return Hoops(_call(_native.round_hoops, (diameter, area, spiral),
                       (spacing, clear_spacing, fy, longitudinal_area)))


def rectangular_hoops(*, width: float, height: float, area_along_width: float,
                      area_along_height: float, gaps: Iterable[float], spacing: float,
                      clear_spacing: float, fy: float, longitudinal_area: float) -> Hoops:
    """Cercos y ganchos rectangulares, medidos entre ejes: width según z y height según y.

    area_along_width y area_along_height: área de todas las ramas en cada dirección. gaps:
    distancias libres entre barras longitudinales vecinas sujetas por una esquina o un gancho,
    en todo el contorno. Lo demás, como en round_hoops."""
    return Hoops(_call(_native.rectangular_hoops, [height, width],
                       [area_along_height, area_along_width], [float(g) for g in gaps],
                       (spacing, clear_spacing, fy, longitudinal_area)))


def concrete_confined(*, strength: float, peak_strain: float, E: float, hoops: Hoops,
                      last_strain: float) -> Concrete:
    """Hormigón confinado por estribos, con el modelo de Mander, Priestley y Park (1988).

    strength y peak_strain: los del hormigón sin confinar. E: módulo tangente inicial. La curva
    llega hasta last_strain."""
    return Concrete("confined", ((strength, peak_strain), (E, last_strain), hoops.pressures))


def concrete_cover(*, strength: float, peak_strain: float, E: float,
                   spalling_strain: float) -> Concrete:
    """Recubrimiento del mismo modelo: desde el doble de peak_strain cae en línea recta hasta
    cero en spalling_strain."""
    return Concrete("cover", ((strength, peak_strain), (E, spalling_strain)))


def confined_strength(*, strength: float, peak_strain: float, E: float, hoops: Hoops) -> float:
    """Resistencia del hormigón confinado."""
    return _call(_native.confined_strength, (strength, peak_strain, E), hoops.pressures)


def steel(*, E: float, fy: float) -> Steel:
    """Acero elástico hasta fy y después constante."""
    return Steel(((fy / E, fy),))


def steel_linear(E: float) -> Steel:
    """Acero elástico sin límite, para cargas de servicio."""
    return Steel(((1.0, E),))


def steel_points(points: Iterable[Sequence[float]]) -> Steel:
    """Rectas por (deformación, tensión), positivas, desde el origen."""
    return Steel(tuple(_pairs(points)))


@dataclass(frozen=True)
class CrackWidth:
    """Ancho de fisura junto a la barra más traccionada y en la cara de ese lado."""

    bar: float
    face: float


@dataclass(frozen=True)
class Bond:
    """Factores de la adherencia que separan las fisuras; los da la norma.

    depth: profundidad del hormigón que fisuran las barras, desde la cara más traccionada; no
    pasa del eje neutro. cover_factor y bond_factor: separación por unidad de recubrimiento
    libre y de diámetro entre cuantía. tensile_strength: resistencia a tracción del hormigón.
    modular_ratio: módulo del acero entre el del hormigón. mean_tension: tensión media del
    hormigón entre fisuras, de 0 a 1 de esa resistencia. least_strain: menor deformación media
    admitida, como parte de la que tiene la barra en la fisura."""

    depth: float
    cover_factor: float
    bond_factor: float
    tensile_strength: float
    modular_ratio: float
    mean_tension: float
    least_strain: float = 0.0


@dataclass(frozen=True)
class Cracks:
    """Fisuras de un estado: separación, deformación que quita el hormigón, ancho, cuantía de
    la franja traccionada, recubrimiento libre y diámetro equivalente."""

    spacing: float
    stiffening: float
    width: CrackWidth
    ratio: float
    cover: float
    diameter: float


@dataclass(frozen=True)
class Stiffening:
    """Hormigón entre fisuras y su retracción, para las deformaciones medias.

    tensile_strength: tracción que fisura el hormigón. persistence: parte de la ayuda entre
    fisuras que queda, de 0 a 1; las cargas largas o repetidas la reducen. shrinkage:
    acortamiento libre del hormigón, positivo."""

    tensile_strength: float
    persistence: float
    shrinkage: float = 0.0


@dataclass(frozen=True)
class MeanState:
    """Deformaciones medias (ε0, κy, κz) y parte del estado fisurado, de 0 a 1."""

    strains: tuple[float, float, float]
    cracked: float


@dataclass(frozen=True)
class ServiceState:
    """Deformaciones y tensiones que equilibran una fuerza, con el hormigón sin tracción.

    strains: deformación en el origen, κy y κz, con ε = ε0 + κy z − κz y. angle: dirección de
    la cara más comprimida, de +y hacia +z, en rad. face_strain y far_strain: deformación de esa
    cara y de la opuesta. concrete_stress: compresión máxima, positiva, en cada hormigón: el del
    contorno y después el de cada zona. bars: (deformación, tensión) de cada barra, con tracción
    positiva."""

    force: Force
    strains: tuple[float, float, float]
    angle: float
    face_strain: float
    far_strain: float
    concrete_stress: Sequence[float]
    bars: Sequence[tuple[float, float]]
    _native: _native.SectionState = field(repr=False, compare=False)

    def crack_width(self, *, spacing: float, stiffening: float = 0.0) -> CrackWidth:
        """Separación de fisuras por deformación, menos stiffening.

        stiffening es la deformación media que quita el hormigón entre fisuras. Los dos valores
        los da la norma."""
        return CrackWidth(*_call(self._native.crack_width, spacing, stiffening))

    @property
    def stiffness(self) -> float | None:
        """Rigidez secante a flexión, momento entre curvatura; None sin momento."""
        return self._native.stiffness(list(self.force))


class Section:
    """Hormigones y barras de una sección. Cada método with_ devuelve otra, sin cambiar esta."""

    def __init__(self, shape: Shape, concrete: Concrete) -> None:
        self._native = _call(_native.SectionParts, shape._native, _curve(concrete))

    @classmethod
    def _of(cls, native: _native.SectionParts) -> Section:
        section = cls.__new__(cls)
        section._native = native
        return section

    def with_region(self, shape: Shape, concrete: Concrete) -> Section:
        """Otro hormigón en una parte, como un núcleo confinado o una capa de compresión.

        La zona va dentro del contorno, sin tapar huecos ni solaparse con otra."""
        return self._of(_call(self._native.with_region, shape._native, _curve(concrete)))

    def with_bars(self, bars: Iterable[Bar], steel: Steel) -> Section:
        """Barras de un acero; otra llamada añade las de otro."""
        found = [(bar.area, bar.y, bar.z) for bar in bars]
        return self._of(_call(self._native.with_bars, found, list(steel.points)))

    def centered(self) -> Section:
        """La misma sección con el origen en el centroide del contorno, donde el análisis pone
        la barra."""
        return self._of(self._native.centered())

    @property
    def shape(self) -> Shape:
        """Contorno de hormigón."""
        return Shape(self._native.shape)

    @property
    def bars(self) -> list[Bar]:
        """Barras en el orden en que se dieron."""
        return [Bar(*bar) for bar in self._native.bars]

    def strength(self, *, crushing: float, uniform: float | None = None,
                 steel_limit: float | None = None,
                 factors: Iterable[Sequence[float]] = (),
                 compression_cap: float = 1.0) -> SectionStrength:
        """Resistencia con unos límites de deformación y unos factores.

        crushing: deformación de la cara más comprimida al agotarse, positiva.
        uniform: la de compresión uniforme, si la norma da otra menor.
        steel_limit: la máxima de la barra más traccionada, si la norma la limita.
        factors: pares (deformación de la barra más traccionada, factor) para normas que
        reducen la sección; las que reducen cada material pasan curvas ya reducidas y lo dejan
        vacío.
        compression_cap: parte de la compresión pura reducida que se puede usar."""
        return SectionStrength(_call(
            _native.SectionCapacity, self._native, (crushing, uniform, steel_limit),
            _pairs(factors) or [(0.0, 1.0)], compression_cap))

    def cracks(self, state: ServiceState, bond: Bond) -> Cracks | None:
        """Separación y ancho de las fisuras de un estado de esta sección; None sin barras
        traccionadas."""
        found = _call(self._native.cracks, state._native, [
            bond.depth, bond.cover_factor, bond.bond_factor, bond.tensile_strength,
            bond.modular_ratio, bond.mean_tension, bond.least_strain])
        if found is None:
            return None
        spacing, stiffening, width, ratio, cover, diameter = found
        return Cracks(spacing, stiffening, CrackWidth(*width), ratio, cover, diameter)

    def service_state(self, force: Sequence[float]) -> ServiceState:
        """Deformaciones y tensiones con unas cargas de servicio.

        Use concrete_linear y steel_linear, u otras curvas; un bloque de tensiones solo da
        resistencia."""
        n, my, mz = _force(force)
        native = _call(self._native.service_state, [n, my, mz])
        return ServiceState((n, my, mz), *native.values(), native)

    def mean_state(self, force: Sequence[float], stiffening: Stiffening) -> MeanState:
        """Deformaciones medias entre las de la sección entera y las de una fisura.

        Sirve para flechas, con mamut_engine.member. Con un módulo del hormigón reducido por la
        fluencia, son las de una carga larga."""
        values = (stiffening.tensile_strength, stiffening.persistence, stiffening.shrinkage)
        return MeanState(*_call(self._native.mean_state, _force(force), values))


class SectionStrength:
    """Resistencia de una sección a N, My y Mz; la crea Section.strength."""

    def __init__(self, native: _native.SectionCapacity) -> None:
        self._native = native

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

    def balanced(self, angle: float, axial: float = 0.0,
                 yield_strain: float | None = None) -> Balanced:
        """Estado equilibrado con la cara comprimida en angle, como en curve.

        axial: axil que hay que equilibrar, ya reducido, con tracción positiva. yield_strain:
        deformación de fluencia del acero más lejano; sin ella, donde su curva deja la recta."""
        point, axis, steel = _call(self._native.balanced, angle, axial, yield_strain)
        return Balanced(StrengthPoint(*point), axis,
                        None if steel is None else BalancedSteel(*steel))


def _curve(concrete: Concrete) -> tuple[str, list[tuple[float, float]]]:
    return concrete.kind, list(concrete.values)


def _force(values: Sequence[float]) -> list[float]:
    n, my, mz = values
    return [float(n), float(my), float(mz)]


def _point(values: tuple[Force, float, float, float, float, bool] | None) -> (
        StrengthPoint | None):
    return None if values is None else StrengthPoint(*values)
