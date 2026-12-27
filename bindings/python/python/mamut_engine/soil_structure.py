"""Interacción dinámica entre el suelo y la estructura.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en soil_structure. Con units, los números que recibe y los resultados van en ese
sistema; los tiempos, en s. Structure.base_springs pone los mismos resortes en un modelo.
"""
from ._areas import soil_structure as run
from .views import (
    CoupledStructure as CoupledStructure,
    GroundSpring as GroundSpring,
    Impedance as Impedance,
    SoilStructure as SoilStructure,
)

__all__ = ["run", "CoupledStructure", "GroundSpring", "Impedance", "SoilStructure"]
