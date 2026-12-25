"""Secciones de hormigón armado y celosías de bielas y tirantes con fuerzas dadas.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en concrete_sections y concrete_trusses. Con units, los números que recibe y los resultados van en
ese sistema.
"""
from ._areas import concrete_sections as run
from .section_views import (
    ConcreteSection as ConcreteSection,
    SectionService as SectionService,
    SectionStrength as SectionStrength,
    SectionWeb as SectionWeb,
    ShearUse as ShearUse,
)
from .views import (
    ConcreteTruss as ConcreteTruss,
    TrussOutside as TrussOutside,
)

__all__ = ["run", "ConcreteSection", "ConcreteTruss", "SectionService", "SectionStrength",
           "SectionWeb", "ShearUse", "TrussOutside"]
