"""Sistemas de unidades compatibles y conversión. El catálogo es el del motor.

    from mamut_engine import units
    units.table("kN-m")["density"]         # 't/m³'
    units.convert(250, "kgf/cm2", "MPa")   # 24.516625
    units.read("200 GPa", "stress")        # 200000000000.0, en Pa
"""
from __future__ import annotations

from functools import lru_cache
from typing import Literal, TypeAlias

# El módulo completo: facade importa este antes de definir _call.
from . import _native, facade

UnitSystem = Literal["SI", "kN-m", "N-mm", "tonf-m", "kip-in"]
Quantity = Literal[
    "length", "area", "inertia", "force", "moment", "stress", "force_per_length",
    "rotational_stiffness", "mass", "rotational_mass", "density", "acceleration", "time",
    "angle", "temperature", "temperature_gradient", "expansion",
    "unit_weight", "warping"]
# Un número va en las unidades del modelo; un texto lleva la suya, como "200 GPa".
Value: TypeAlias = float | str


class UnitsWarning(UserWarning):
    """Un valor del modelo o un desplazamiento indica un posible error de unidades."""


class Units:
    """Convierte entre un sistema y el SI con las razones exactas del motor."""

    def __init__(self, system: UnitSystem) -> None:
        self.system = system
        self._ratios = {name: (numerator, denominator) for name, _, numerator, denominator
                        in facade._call(_native.unit_system, system)}

    def to_si(self, value: Value, quantity: Quantity) -> float:
        """Valor en SI; un texto se convierte desde su propia unidad."""
        if isinstance(value, str):
            value = read(value, quantity, self.system)
        numerator, denominator = self._ratios[quantity]
        return float(value) * numerator / denominator

    def from_si(self, value: float, quantity: Quantity) -> float:
        """Valor del motor, en este sistema."""
        numerator, denominator = self._ratios[quantity]
        return value * denominator / numerator


@lru_cache(maxsize=None)
def units_of(system: UnitSystem) -> Units:
    """Conversor de un sistema; otro nombre lanza InvalidInputError con la lista."""
    return Units(system)


def table(system: UnitSystem) -> dict[Quantity, str]:
    """Unidad de cada magnitud: las que se pueden usar juntas en ese sistema."""
    return {name: symbol for name, symbol, _, _ in facade._call(_native.unit_system, system)}


def convert(value: float, unit: str, to: str) -> float:
    """Convierte entre dos unidades; InvalidInputError si miden magnitudes distintas."""
    return facade._call(_native.convert_units, value, unit, to)


def read(text: str, quantity: Quantity, system: UnitSystem = "SI") -> float:
    """Lee un valor con su unidad, como "200 GPa", y lo devuelve en el sistema indicado."""
    return facade._call(_native.read_quantity, text, quantity, system)
