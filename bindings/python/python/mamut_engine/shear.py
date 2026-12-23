"""Cortante y torsión del hormigón armado, con una celosía de estribos y bielas.

El ángulo de las bielas, la tensión que resisten y el aporte del hormigón cambian con cada
norma, así que los da quien llama, ya reducidos. Las fuerzas son magnitudes positivas. No
convierte unidades: use las de una misma fila de units.

    from mamut_engine import sections, shear
    struts = shear.Struts(stress=10e6, cot=1.0)
    web = shear.Web(width=0.3, lever_arm=0.5, concrete=90e3, struts=struts)
    stirrups = shear.Stirrups(area=157e-6, legs=2, spacing=0.15, strength=420e6)
    web.strength(stirrups).total
    tube = shear.tube_inside(sections.rectangle(width=0.3, height=0.6), thickness=0.1)
    shear.combined(web, stirrups, shear=150e3, torsion=(tube, 10e3)).stirrups  # hasta 1
"""
from __future__ import annotations

from dataclasses import dataclass, replace
from typing import Sequence

from . import _native
from .facade import _call
from .sections import Shape


@dataclass(frozen=True)
class Struts:
    """Bielas de hormigón: tensión que resisten y cotangente de su ángulo; 1 es 45°."""

    stress: float
    cot: float


@dataclass(frozen=True)
class Stirrups:
    """Estribos cerrados perpendiculares a la barra.

    area y legs: área total y número de las ramas que cruzan una fisura. La torsión solo carga
    las exteriores, una por pared. strength: tensión que resisten."""

    area: float
    legs: int
    spacing: float
    strength: float


@dataclass(frozen=True)
class ShearStrength:
    """Resistencia a cortante: aporte del hormigón y de los estribos, cortante que aplasta las
    bielas y total."""

    concrete: float
    steel: float
    crushing: float
    total: float


@dataclass(frozen=True)
class Web:
    """Alma que resiste cortante en una dirección.

    width: ancho mínimo. lever_arm: brazo entre la compresión y la tracción de la flexión.
    concrete: cortante que toma el hormigón sin estribos; cero si la norma no lo suma."""

    width: float
    lever_arm: float
    concrete: float
    struts: Struts

    def strength(self, stirrups: Stirrups) -> ShearStrength:
        """Resistencia con unos estribos."""
        return ShearStrength(*_call(_native.shear_strength, _web(self), _stirrups(stirrups)))

    def required_stirrups(self, shear: float, *, strength: float) -> float | None:
        """Área de estribos por longitud que necesita un cortante; None si aplasta las bielas."""
        return _call(_native.shear_required, _web(self), shear, strength)

    def strongest(self, stirrups: Stirrups, cots: Sequence[float]) -> Web:
        """La misma alma con el ángulo de bielas que más resiste, entre dos cotangentes.

        Es el que agota a la vez estribos y bielas, o el límite más próximo. Los límites los da
        la norma; la cotangente que tenía struts no cuenta."""
        cot = _call(_native.shear_strongest, _web(self), _stirrups(stirrups), list(cots))
        return replace(self, struts=replace(self.struts, cot=cot))


@dataclass(frozen=True)
class TorsionStrength:
    """Momento torsor que agota los estribos, las barras longitudinales y las bielas, y el
    menor de los tres."""

    stirrups: float
    longitudinal: float
    crushing: float
    total: float


@dataclass(frozen=True)
class Tube:
    """Tubo cerrado de pared delgada que resiste la torsión.

    area y perimeter son los de la línea media de la pared; tube_inside los calcula."""

    area: float
    perimeter: float
    thickness: float

    def strength(self, struts: Struts, stirrups: Stirrups, *, longitudinal: float,
                 longitudinal_strength: float) -> TorsionStrength:
        """Resistencia con unos estribos y un área total de barras alrededor del perímetro."""
        return TorsionStrength(*_call(
            _native.torsion_strength, _tube(self), (struts.stress, struts.cot),
            _stirrups(stirrups), (longitudinal, longitudinal_strength)))

    def cracking(self, tensile_stress: float) -> float:
        """Momento torsor que fisura la pared con una tensión de tracción."""
        return _call(_native.torsion_cracking, _tube(self), tensile_stress)


@dataclass(frozen=True)
class Combined:
    """Parte de la resistencia que usan juntos cortante y torsión; hasta 1, resiste.

    stirrups: rama exterior del estribo. struts: bielas de la pared más cargada.
    longitudinal: tracción que suman a las barras; de la parte del cortante, la mitad va a cada
    cordón, y la de la torsión se reparte por el perímetro."""

    stirrups: float
    struts: float
    longitudinal: float


def tube_inside(shape: Shape, thickness: float) -> Tube:
    """Tubo con una pared de ese espesor junto al contorno. No tiene en cuenta los huecos."""
    return Tube(*_call(_native.torsion_tube, shape._native, thickness))


def combined(web: Web, stirrups: Stirrups, *, shear: float,
             torsion: tuple[Tube, float] | None = None) -> Combined:
    """Cortante y, si hay, torsión con el tubo que la resiste.

    Los porcentajes de las bielas se suman, como en una sección hueca; una maciza tiene algo de
    reserva."""
    around = None if torsion is None else (_tube(torsion[0]), torsion[1])
    return Combined(*_call(_native.shear_combined, _web(web), _stirrups(stirrups), shear, around))


@dataclass(frozen=True)
class Side:
    """Una dirección de la barra: su alma, sus estribos y el cortante que resisten."""

    web: Web
    stirrups: Stirrups
    shear: float


def combined_both(y: Side, z: Side, *, exponent: float,
                  torsion: tuple[Tube, float] | None = None) -> Combined:
    """Cortante en dos direcciones perpendiculares a la vez y, si hay, torsión.

    exponent une las partes a y b de las dos direcciones como (aⁿ + bⁿ)^(1/n): 1 las suma y 2
    es una elipse, exacta en una sección circular. Lo elige la norma. El aporte del hormigón no
    se cuenta dos veces."""
    around = None if torsion is None else (_tube(torsion[0]), torsion[1])
    sides = [(_web(s.web), _stirrups(s.stirrups), s.shear) for s in (y, z)]
    return Combined(*_call(_native.shear_combined_both, sides, around, exponent))


def _stirrups(value: Stirrups) -> tuple[float, int, float, float]:
    return value.area, value.legs, value.spacing, value.strength


def _web(value: Web) -> tuple[float, float, float, tuple[float, float]]:
    struts = value.struts
    return value.width, value.lever_arm, value.concrete, (struts.stress, struts.cot)


def _tube(value: Tube) -> tuple[float, float, float]:
    return value.area, value.perimeter, value.thickness
