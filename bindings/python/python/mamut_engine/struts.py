"""Bielas y tirantes: muros bajos, vigas de acople cortas, vigas de gran canto y ménsulas.

La pieza se modela como una celosía plana: bielas de hormigón, que solo empujan, y tirantes de
acero. Su resistencia es la mayor carga con fuerzas en equilibrio que no superan ninguna barra.
Es segura si las barras son dúctiles, no necesita rigideces y suma varios caminos de carga. La
celosía y la resistencia de cada barra las da quien llama. No convierte unidades: use las de una
misma fila de units.

    from mamut_engine import struts
    # Muro de 4 por 3 m empujado arriba: una biela y el tirante del borde.
    wall = struts.Truss(
        nodes={"a": (0, 0), "b": (4, 0), "c": (0, 3)},
        bars={"edge": struts.tie("a", "c", 300e3), "strut": struts.strut("b", "c", 2e6)},
        supports={"a": (True, True), "b": (True, True)},
    )
    wall.strength({"c": (100e3, 0)}).factor  # 4.0
"""
from __future__ import annotations

from dataclasses import dataclass
from typing import Mapping

from . import _native
from .facade import _call

Force = tuple[float, float]


@dataclass(frozen=True)
class Bar:
    """Barra entre dos nudos, con su resistencia a compresión y a tracción, positivas."""

    start: str
    end: str
    compression: float
    tension: float


def strut(start: str, end: str, strength: float) -> Bar:
    """Biela: solo empuja."""
    return Bar(start, end, strength, 0.0)


def tie(start: str, end: str, strength: float) -> Bar:
    """Tirante: solo tira."""
    return Bar(start, end, 0.0, strength)


@dataclass(frozen=True)
class Strength:
    """Mayor carga que resiste la celosía.

    factor: veces la carga, además de las fijas; 0 si ninguna fuerza la equilibra. forces: la de
    cada barra con esa carga, tracción positiva; puede haber otro reparto igual de válido.
    reactions: fuerza del apoyo sobre cada nudo apoyado."""

    factor: float
    forces: dict[str, float]
    reactions: dict[str, Force]


@dataclass(frozen=True)
class Truss:
    """Celosía plana. supports dice si cada nudo apoyado está sujeto en x y en y."""

    nodes: Mapping[str, tuple[float, float]]
    bars: Mapping[str, Bar]
    supports: Mapping[str, tuple[bool, bool]]

    def strength(self, load: Mapping[str, Force],
                 fixed: Mapping[str, Force] | None = None) -> Strength | None:
        """Mayor factor de load, junto con las cargas fijas, como la gravedad en un sismo.

        None si no resiste ni las fijas. Para el sentido contrario, cambie el signo de load."""
        places = {name: i for i, name in enumerate(self.nodes)}

        def place(name: str) -> int:
            if name not in places:
                raise ValueError(f"El nudo {name!r} no está en la celosía.")
            return places[name]

        def forces(values: Mapping[str, Force]) -> list[tuple[int, list[float]]]:
            return [(place(name), [float(v) for v in force]) for name, force in values.items()]

        truss = (
            [[float(v) for v in point] for point in self.nodes.values()],
            [([place(b.start), place(b.end)], b.compression, b.tension)
             for b in self.bars.values()],
            [(place(name), list(held)) for name, held in self.supports.items()],
        )
        found = _call(_native.truss_strength, truss, forces(fixed or {}), forces(load))
        if found is None:
            return None
        factor, carried, reactions = found
        return Strength(factor, dict(zip(self.bars, carried)),
                        {name: (reactions[place(name)][0], reactions[place(name)][1])
                         for name in self.supports})


def strut_width(*, bearing: float, tie_height: float, angle: float) -> float:
    """Ancho de una biela en un nudo con apoyo y tirante perpendiculares.

    bearing: largo del apoyo en la dirección del tirante. tie_height: alto del hormigón que
    abraza el tirante. angle: entre la biela y el tirante, en radianes."""
    return _call(_native.truss_strut_width, bearing, tie_height, angle)
