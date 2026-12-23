"""Mecánica de una barra entera: flecha a partir de la curvatura y momentos por esbeltez.

Trabaja con diagramas a lo largo de la barra, sin analizar ninguna estructura. La rigidez y la
imperfección las da quien llama. No convierte unidades: use las de una misma fila de units.

    from mamut_engine import member
    # Curvatura de una viga apoyada de 6 m, en su inicio, centro y final.
    curvature = [member.Piece(0, 6, (0, 1.5e-3, 0))]
    member.deflections(curvature)
"""
from __future__ import annotations

from dataclasses import dataclass
from typing import Iterable, Literal

from . import _native
from .facade import _call


@dataclass(frozen=True)
class Piece:
    """Tramo de un diagrama: posiciones de inicio y final, y valores en el inicio, el centro y
    el final, unidos por una parábola."""

    start: float
    end: float
    values: tuple[float, float, float]


@dataclass(frozen=True)
class Added:
    """Momento que añade la esbeltez en el centro y al final de un tramo."""

    middle: float
    end: float


def _pieces(pieces: Iterable[Piece]) -> list[tuple[float, float, list[float]]]:
    return [(p.start, p.end, [float(v) for v in p.values]) for p in pieces]


def deflections(curvature: Iterable[Piece],
                reference: Literal["chord", "start", "end"] = "chord") -> list[float]:
    """Flecha al inicio del primer tramo y al final de cada uno.

    La curvatura es la segunda derivada de la flecha. reference: la recta entre los extremos, o
    la tangente en el inicio o en el final para un voladizo."""
    return _call(_native.member_deflections, _pieces(curvature), reference)


@dataclass(frozen=True)
class Slender:
    """Barra comprimida entre dos extremos que no se desplazan de lado.

    stiffness: rigidez a flexión EI; con un factor de longitud eficaz k, EI/k². compression:
    positiva. bow: imperfección inicial máxima, en forma de media onda de seno."""

    length: float
    stiffness: float
    compression: float
    bow: float = 0.0

    def _values(self) -> tuple[float, float, float, float]:
        return self.length, self.stiffness, self.compression, self.bow

    @property
    def buckling_load(self) -> float:
        """Compresión de pandeo, π² EI / L²."""
        return _call(_native.member_buckling_load, self._values())

    def moments(self, first: Iterable[Piece]) -> list[Added]:
        """Momentos que la barra suma a los del diagrama al curvarse, sin la imperfección.

        El diagrama va de 0 a la longitud. Si la compresión llega a la de pandeo, falla."""
        return [Added(*a) for a in _call(_native.member_slender, _pieces(first), self._values())]

    def bow_moment(self, at: float) -> float:
        """Momento máximo que suma la imperfección a una distancia del inicio."""
        return _call(_native.member_bow_moment, at, self._values())
