"""Registros de vibración, confort y fatiga, sin modelo.

Los límites, los factores de peso y las curvas S-N son de la norma que se aplica, así que los
da quien llama. No convierte unidades: use las de una misma fila de units, con el tiempo en s.

    from mamut_engine import vibration
    floor = results.time_history.node(7)
    ux = [row[0] for row in floor.accelerations]
    spectrum = vibration.response_spectrum(ux, time_step=0.01, periods=[0.1, 0.2], damping=0.02)
    vibration.running_rms(ux, time_step=0.01, window=1.0)
    curve = vibration.SnCurve.power(range=71e6, cycles=2e6, slope=3)
    curve.damage(vibration.rainflow(stresses))  # se espera el fallo cerca de 1
"""
from __future__ import annotations

from dataclasses import dataclass
from typing import Sequence

from . import _native
from .facade import _call


@dataclass(frozen=True)
class SpectralPoint:
    """Máximos, sin signo, de un oscilador con un periodo, en s; el cero es un cuerpo rígido."""

    period: float
    displacement: float
    """Relativo al suelo."""
    velocity: float
    """Relativa al suelo."""
    acceleration: float
    """Absoluta."""
    pseudo_acceleration: float
    """ω² por el desplazamiento: la que toma Structure.response_spectrum."""


def response_spectrum(record: Sequence[float], *, time_step: float, periods: Sequence[float],
                      damping: float) -> list[SpectralPoint]:
    """Espectro de respuesta de un registro de aceleraciones, recto entre puntos.

    Con la aceleración absoluta de un nudo es un espectro de piso, para equipos mucho más ligeros
    que el piso; el paso debe caber diez veces o más en el periodo del equipo."""
    found = _call(_native.vibration_spectrum, _floats(record), time_step, _floats(periods),
                  damping)
    return [SpectralPoint(*point) for point in found]


def broaden(periods: Sequence[float], values: Sequence[float], *,
            fraction: float) -> list[float]:
    """Mayor valor de un espectro entre (1 − fraction) y (1 + fraction) veces cada frecuencia,
    para cubrir el error en las frecuencias de la estructura. Periodos en orden ascendente."""
    return _call(_native.vibration_broaden, _floats(periods), _floats(values), fraction)


def rms(values: Sequence[float]) -> float:
    """Media cuadrática de una historia a pasos iguales."""
    return _call(_native.vibration_rms, _floats(values))


def running_rms(values: Sequence[float], *, time_step: float, window: float) -> list[float]:
    """Media cuadrática de los últimos window segundos en cada paso donde están completos.

    La mayor es el valor máximo de la vibración transitoria."""
    return _call(_native.vibration_running_rms, _floats(values), time_step, window)


def vibration_dose(values: Sequence[float], *, time_step: float) -> float:
    """Dosis de vibración, (∫ a⁴ dt)^¼."""
    return _call(_native.vibration_dose, _floats(values), time_step)


def peak_factor(frequency: float, *, duration: float) -> float:
    """Factor de pico de Davenport: el máximo esperado en duration segundos sobre la media
    cuadrática, para una frecuencia media en Hz."""
    return _call(_native.vibration_peak_factor, frequency, duration)


@dataclass(frozen=True)
class Cycle:
    """Ciclo de una historia de tensiones."""

    range: float
    """Máximo menos mínimo."""
    mean: float
    """Media de los dos."""
    count: float
    """1, o 0,5 si no se cierra."""
    ends: tuple[int, int] = (0, 0)
    """Posición de sus extremos en la historia."""


def rainflow(history: Sequence[float]) -> list[Cycle]:
    """Ciclos que cierra un material a lo largo de una historia, por el método rainflow."""
    found = _call(_native.fatigue_rainflow, _floats(history))
    return [Cycle(range, mean, count, (ends[0], ends[1])) for range, mean, count, ends in found]


@dataclass(frozen=True)
class SnCurve:
    """Ciclos que resiste un detalle con cada rango de tensión.

    points: [rango, ciclos] del mayor rango al menor, unidos por rectas entre logaritmos; por
    encima del primero sigue su recta. extend prolonga la última hacia los rangos menores; sin
    él, no dañan."""

    points: Sequence[tuple[float, float]]
    extend: bool = False

    @classmethod
    def power(cls, *, range: float, cycles: float, slope: float) -> SnCurve:
        """Una sola recta de pendiente slope por un punto, sin límite de fatiga."""
        return cls(((range, cycles), (range / 10, cycles * 10**slope)), extend=True)

    def cycles(self, range: float) -> float | None:
        """Ciclos hasta el fallo con un rango; None si no daña."""
        found, = _call(_native.fatigue_cycles, self._points(), self.extend, [float(range)])
        return found

    def damage(self, cycles: Sequence[Cycle]) -> float:
        """Suma de Miner de unos ciclos: se espera el fallo cerca de 1.

        No cuenta el orden ni la tensión media de los ciclos; para corregir el rango por su
        media, cámbielo antes con dataclasses.replace."""
        return _call(_native.fatigue_damage, self._points(), self.extend, _cycles(cycles))

    def _points(self) -> list[list[float]]:
        return [_floats(point) for point in self.points]


def equivalent_range(cycles: Sequence[Cycle], *, slope: float) -> float:
    """Rango constante que, con el mismo número de ciclos, hace el mismo daño en una curva de
    una sola pendiente."""
    return _call(_native.fatigue_equivalent, _cycles(cycles), slope)


def _floats(values: Sequence[float]) -> list[float]:
    return [float(value) for value in values]


def _cycles(cycles: Sequence[Cycle]) -> list[tuple[float, float, float, list[int]]]:
    return [(c.range, c.mean, c.count, list(c.ends)) for c in cycles]
