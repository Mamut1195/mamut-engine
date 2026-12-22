"""Leyes de materiales y secciones de fibras sueltas, sin crear un modelo. Tracción positiva.

    from mamut_engine import materials
    steel = materials.steel_bilinear(E=200e9, fy=420e6, b=0.01)
    stresses = steel.path([0, 0.004, -0.004])  # sigue la historia, con descarga
"""
from __future__ import annotations

from typing import Literal, Sequence

from . import _native
from .facade import _call


class Law:
    """Ley uniaxial. Quien la usa conserva la historia: state entra y sale de respond."""

    def __init__(self, native: _native.Law) -> None:
        self._native = native

    @property
    def kind(self) -> str:
        """Nombre de la ley en el motor."""
        return self._native.kind

    @property
    def initial_state(self) -> list[float]:
        """Historia del material sin cargar; vacía si no tiene."""
        return self._native.initial_state

    def respond(self, strain: float,
                state: Sequence[float] | None = None) -> tuple[float, float, list[float]]:
        """Tensión (Pa), módulo tangente (Pa) y nueva historia para una deformación total."""
        history = self.initial_state if state is None else [float(v) for v in state]
        return _call(self._native.respond, strain, history)

    def path(self, strains: Sequence[float]) -> list[float]:
        """Tensiones al recorrer las deformaciones en orden, desde el material sin cargar."""
        state, stresses = self.initial_state, []
        for strain in strains:
            stress, _, state = self.respond(strain, state)
            stresses.append(stress)
        return stresses


def elastic(E: float) -> Law:
    """Elástica lineal."""
    return Law(_call(_native.law_elastic, E))


def elastic_cubic(E: float, C: float) -> Law:
    """Elástica no lineal: tensión = E ε + C ε³."""
    return Law(_call(_native.law_cubic, E, C))


def steel_bilinear(E: float, fy: float, b: float) -> Law:
    """Acero bilineal con endurecimiento cinemático; b es el módulo tras fluir entre E."""
    return Law(_call(_native.law_steel, E, fy, b))


def multilinear(points: Sequence[tuple[float, float]],
                mode: Literal["both", "compression_only", "tension_only"] = "both") -> Law:
    """Elástica por tramos (deformación, tensión).

    mode: "both", "compression_only" o "tension_only"."""
    return Law(_call(_native.law_multilinear,
                     [(float(e), float(s)) for e, s in points], mode))


def concrete_kent_park(fc: float, *, hoop_ratio: float, core_width: float,
                       hoop_spacing: float) -> Law:
    """Hormigón de Kent y Park, solo carga creciente y sin tracción.

    fc en Pa, positiva; hoop_ratio es la cuantía volumétrica de estribos; core_width y
    hoop_spacing, en m."""
    return Law(_call(_native.law_kent_park, fc, hoop_ratio, core_width, hoop_spacing))


def moment_curvature(*, width: float, height: float, bars: Sequence[tuple[float, float]],
                     fc: float, hoop_ratio: float, core_width: float, hoop_spacing: float,
                     E: float, fy: float, b: float, curvatures: Sequence[float],
                     axial_force: float = 0.0, strips: int = 64) -> list[float]:
    """Momentos (N·m) de una sección rectangular de hormigón armado para cada curvatura.

    bars: pares (área en m², y en m desde el centro). axial_force: N, tracción positiva.
    Las curvaturas (1/m) se aplican en orden desde la sección sin cargar. El hormigón es
    concrete_kent_park y el acero, steel_bilinear. Una curvatura sin equilibrio lanza
    NotConverged o Unstable."""
    points = _call(_native.moment_curvature, (width, height), strips,
                   (fc, hoop_ratio, core_width, hoop_spacing), (E, fy, b),
                   [(float(area), float(y)) for area, y in bars], axial_force,
                   [float(k) for k in curvatures])
    return [moment for _, moment in points]
