"""Presiones de un sólido a granel en las paredes y la tolva de un silo.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en silos. Con units, los números que recibe y los resultados van en ese
sistema.
"""
from ._areas import silos as run
from .views import (
    CaseValue as CaseValue,
    SiloPeak as SiloPeak,
    BinStation as BinStation,
    HopperStation as HopperStation,
    HopperState as HopperState,
    SiloState as SiloState,
    SiloHopper as SiloHopper,
    Silo as Silo,
)

__all__ = ["run", "CaseValue", "SiloPeak", "BinStation", "HopperStation", "HopperState",
           "SiloState", "SiloHopper", "Silo"]
