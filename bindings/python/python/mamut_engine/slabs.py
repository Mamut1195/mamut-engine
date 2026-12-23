"""Armadura de losas: momentos que piden las barras en dos direcciones, con la torsión.

Los momentos van por metro de ancho, con los signos de los resultados de una lámina: Mx dobla la
franja en x y lo resisten las barras en x, y uno positivo estira la cara +z. Una cara resiste si
sus barras cubren el momento en cualquier dirección. No convierte unidades: use las de una misma
fila de units.

    from mamut_engine import slabs
    mesh = slabs.Mesh()  # barras en x y en y
    mesh.required(mx=10e3, my=-8e3, mxy=3e3)
    # FaceMoments(positive=(11125.0, 0.0), negative=(0.0, 8900.0))
"""
from __future__ import annotations

import math
from dataclasses import dataclass

from . import _native
from .facade import _call


@dataclass(frozen=True)
class FaceMoments:
    """Momentos de las barras de cada cara, por metro, uno por dirección y nunca negativos.

    positive: cara que estira un momento positivo. negative: la otra."""

    positive: tuple[float, float]
    negative: tuple[float, float]


@dataclass(frozen=True)
class Mesh:
    """Dos direcciones de barras. angles: desde x hacia y, en radianes."""

    angles: tuple[float, float] = (0.0, math.pi / 2)

    def required(self, mx: float, my: float, mxy: float) -> FaceMoments:
        """Momentos que necesitan las barras, con la menor suma en cada cara (Wood y Armer)."""
        positive, negative = _call(_native.slab_required, list(self.angles), (mx, my, mxy))
        return FaceMoments((positive[0], positive[1]), (negative[0], negative[1]))

    def utilization(self, mx: float, my: float, mxy: float, bars: FaceMoments) -> float | None:
        """Demanda entre resistencia de unas barras: hasta 1 resisten.

        None si no resisten esos momentos a ninguna escala, como sin barras en una cara que las
        necesita."""
        return _call(_native.slab_utilization, list(self.angles), (mx, my, mxy),
                     (list(bars.positive), list(bars.negative)))
