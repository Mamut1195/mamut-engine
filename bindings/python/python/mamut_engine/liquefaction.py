"""Licuefacción de un terreno llano por el método simplificado de Seed e Idriss.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en liquefaction. Con units, los números que recibe y los resultados van en ese
sistema.
"""
from ._areas import liquefaction as run
from .views import (
    LiquefactionLayer as LiquefactionLayer,
    LiquefactionLowest as LiquefactionLowest,
    LiquefactionResult as LiquefactionResult,
    LiquefactionProfile as LiquefactionProfile,
)

__all__ = ["run", "LiquefactionLayer", "LiquefactionLowest", "LiquefactionResult",
           "LiquefactionProfile"]
