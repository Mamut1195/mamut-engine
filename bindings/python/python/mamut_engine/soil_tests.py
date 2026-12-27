"""Del ensayo de campo o de laboratorio al dato de cálculo.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en soil_tests. Con units, los números que recibe y los resultados van en ese
sistema. Una correlación solo se usa si se pide por su nombre.
"""
from ._areas import soil_tests as run
from .views import (
    SoilTest as SoilTest,
    SoilTestValue as SoilTestValue,
)

__all__ = ["run", "SoilTest", "SoilTestValue"]
