"""Elementos sueltos, sin crear un modelo: matrices y fuerzas en ejes globales, en SI.

    from mamut_engine import elements
    beam = elements.frame2d(E=200e9, A=0.01, I=8e-5)
    k = beam.stiffness([(0, 0), (4, 0)])  # 6 filas de 6; numpy.array(k) la convierte
"""
from __future__ import annotations

from typing import Sequence

from . import _native
from .facade import _call

Vector = Sequence[float]
Matrix = list[list[float]]


def _vector(values: Vector) -> list[float]:
    result = [float(v) for v in values]
    return result + [0.0] * (3 - len(result))


class Element:
    """Elemento elástico. Las coordenadas de sus nudos, en m, van en cada llamada.

    Filas y columnas siguen el orden de los nudos y, en cada uno, el de dofs."""

    def __init__(self, native: _native.Element) -> None:
        self._native = native

    @property
    def kind(self) -> str:
        """Nombre del elemento en el motor."""
        return self._native.kind

    @property
    def dofs(self) -> list[str]:
        """GDL de cada nudo, como ["Ux", "Uy", "Rz"]."""
        return self._native.dofs

    def stiffness(self, coordinates: Sequence[Vector]) -> Matrix:
        """Matriz de rigidez."""
        return _call(self._native.stiffness, [_vector(c) for c in coordinates])

    def mass(self, coordinates: Sequence[Vector], *, consistent: bool = True) -> Matrix | None:
        """Matriz de masa consistente o concentrada; None si rho es cero."""
        return _call(self._native.mass, [_vector(c) for c in coordinates], consistent)

    def geometric_stiffness(self, coordinates: Sequence[Vector],
                            displacements: Vector) -> Matrix | None:
        """Rigidez geométrica con las fuerzas que producen esos desplazamientos."""
        return _call(self._native.geometric_stiffness, [_vector(c) for c in coordinates],
                     [float(u) for u in displacements])

    def forces(self, coordinates: Sequence[Vector], displacements: Vector) -> list[float]:
        """Fuerzas que hay que aplicar en los nudos para esos desplazamientos."""
        return _call(self._native.forces, [_vector(c) for c in coordinates],
                     [float(u) for u in displacements])

    def uniform_load(self, coordinates: Sequence[Vector], force: Vector) -> list[float]:
        """Fuerzas de nudo equivalentes a una carga global: N/m en barras, N/m² en láminas."""
        return _call(self._native.uniform_load, [_vector(c) for c in coordinates],
                     _vector(force))


def truss(*, E: float, A: float, rho: float = 0.0, dim: int = 3) -> Element:
    """Barra que solo trabaja a axil, en 2D o 3D."""
    if dim not in (2, 3):
        raise ValueError("dim debe ser 2 o 3")
    return Element(_call(_native.truss, dim, E, A, rho))


def frame2d(*, E: float, A: float, I: float, rho: float = 0.0, G: float | None = None,
            Asy: float | None = None) -> Element:
    """Viga-columna en el plano. Con G y Asy se deforma por cortante."""
    if (G is None) != (Asy is None):
        raise ValueError("G y Asy van juntos")
    shear = None if G is None or Asy is None else (G, Asy)
    return Element(_call(_native.frame2d, E, A, I, rho, shear))


def frame3d(*, E: float, G: float, A: float, J: float, Iy: float, Iz: float,
            orientation: Vector, rho: float = 0.0, Asy: float | None = None,
            Asz: float | None = None) -> Element:
    """Viga-columna en el espacio. orientation es la referencia global de z local."""
    return Element(_call(_native.frame3d, E, G, A, J, Iy, Iz, rho, _vector(orientation),
                         [Asy, Asz]))


def shell(*, E: float, nu: float, thickness: float, rho: float = 0.0,
          axis: Vector | None = None) -> Element:
    """Lámina de cuatro nudos para muros y losas. axis es la dirección global de x local."""
    return Element(_call(_native.shell, E, nu, thickness, rho,
                         None if axis is None else _vector(axis)))
