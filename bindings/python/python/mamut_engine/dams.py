"""Secciones de presas de gravedad: deslizamiento, vuelco y tensiones de cada combinación.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en gravity_dams. Con units, los números que recibe y los resultados van en ese
sistema.
"""
from ._areas import gravity_dams as run
from .views import (
    DamAction as DamAction,
    DamCombination as DamCombination,
    DamStress as DamStress,
    DamCrack as DamCrack,
    DamGoverning as DamGoverning,
    DamSection as DamSection,
    GravityDam as GravityDam,
)

__all__ = ["run", "DamAction", "DamCombination", "DamStress", "DamCrack", "DamGoverning",
           "DamSection", "GravityDam"]
