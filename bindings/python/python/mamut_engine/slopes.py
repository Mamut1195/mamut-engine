"""Estabilidad de taludes por equilibrio límite, y desplazamiento de Newmark.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en slopes e infinite_slopes. Con units, los números que recibe y los resultados
van en ese sistema.
"""
from ._areas import slopes as run
from .views import (
    SlopeDisplacement as SlopeDisplacement,
    SlopeDoubt as SlopeDoubt,
    SlopeLowest as SlopeLowest,
    SlopePull as SlopePull,
    SlopeSlice as SlopeSlice,
    SlopeSolution as SlopeSolution,
    SlopeStages as SlopeStages,
    SlopeState as SlopeState,
    Slope as Slope,
    InfiniteSlope as InfiniteSlope,
)

__all__ = ["run", "SlopeDisplacement", "SlopeDoubt", "SlopeLowest", "SlopePull", "SlopeSlice",
           "SlopeSolution", "SlopeStages", "SlopeState", "Slope", "InfiniteSlope"]
