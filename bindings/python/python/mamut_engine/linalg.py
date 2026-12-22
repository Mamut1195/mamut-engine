"""Solver del motor para matrices simétricas propias, sin crear un modelo.

Una matriz se da por sus entradas no nulas: (filas, columnas, valores), con las dos
mitades; las repetidas se suman. Es el formato de scipy.sparse.coo_array:
(a.row, a.col, a.data).
"""
from __future__ import annotations

from typing import Sequence

from . import _native
from .facade import _call

Entries = tuple[Sequence[int], Sequence[int], Sequence[float]]


def _entries(matrix: Entries) -> tuple[list[int], list[int], list[float]]:
    rows, columns, values = matrix
    return [int(i) for i in rows], [int(i) for i in columns], [float(v) for v in values]


def solve(n: int, matrix: Entries, loads: Sequence[Sequence[float]]) -> list[list[float]]:
    """Resuelve A x = b para cada vector de loads, con una sola factorización.

    Lanza Unstable si la matriz de orden n es singular."""
    return _call(_native.solve, n, _entries(matrix), [[float(v) for v in b] for b in loads])


def lowest_modes(n: int, stiffness: Entries, mass: Entries,
                 count: int) -> tuple[list[float], list[list[float]]]:
    """Los count valores más bajos de K v = w M v y sus vectores, con v·M v = 1.

    Comprueba que no se salte ninguno. En vibraciones, w es el cuadrado de la frecuencia
    angular."""
    return _call(_native.lowest_modes, n, _entries(stiffness), _entries(mass), count)
