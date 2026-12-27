"""Terreno mejorado con columnas de grava o inclusiones rígidas, bajo una carga extensa.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en stone_columns y rigid_inclusions. Con units, los números que recibe y los
resultados van en ese sistema; los ángulos, en rad.
"""
from ._areas import ground_improvement as run
from .views import (
    ColumnBulging as ColumnBulging,
    ImprovedLayer as ImprovedLayer,
    InclusionStation as InclusionStation,
    RigidInclusions as RigidInclusions,
    StoneColumns as StoneColumns,
)

__all__ = ["run", "ColumnBulging", "ImprovedLayer", "InclusionStation", "RigidInclusions",
           "StoneColumns"]
