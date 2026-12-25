"""Cuerpos por elementos finitos: presas, macizos de hormigón y terreno, con agua, calor y tensiones.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en solids. Con units, los números que recibe y los resultados van en ese
sistema, salvo los de calor, que llevan W o J y son iguales en todos. En plane_strain, el espesor
que falta es 1 m con cualquier sistema.
"""
from ._areas import solids as run
from .solid_views import (
    SolidMesh as SolidMesh,
    SolidGradient as SolidGradient,
    SolidFlowPoint as SolidFlowPoint,
    SolidFlow as SolidFlow,
    SolidHeatPoint as SolidHeatPoint,
    SolidHeatState as SolidHeatState,
    SolidHeatPeak as SolidHeatPeak,
    SolidHeatRun as SolidHeatRun,
    SolidStressPeak as SolidStressPeak,
    SolidStressPoint as SolidStressPoint,
    SolidStage as SolidStage,
    SolidTrial as SolidTrial,
    SolidReduction as SolidReduction,
    Solids as Solids,
)

__all__ = ["run", "SolidMesh", "SolidGradient", "SolidFlowPoint", "SolidFlow", "SolidHeatPoint",
           "SolidHeatState", "SolidHeatPeak", "SolidHeatRun", "SolidStressPeak",
           "SolidStressPoint", "SolidStage", "SolidTrial", "SolidReduction", "Solids"]
