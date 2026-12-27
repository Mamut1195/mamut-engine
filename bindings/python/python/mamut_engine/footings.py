"""Zapatas con las fuerzas de sus columnas dadas: suelo, vuelco, deslizamiento y hormigón.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, los
mismos de foundations y concrete_design, y sus resultados se leen en footings y
concrete_footings. Con units, los números que recibe y los resultados van en ese sistema.
"""
from ._areas import footings as run
from .views import (
    ConcreteFooting as ConcreteFooting,
    ConcreteFootingCase as ConcreteFootingCase,
    Footing as Footing,
    FootingBearing as FootingBearing,
    FootingCase as FootingCase,
    FootingCheck as FootingCheck,
    FootingCut as FootingCut,
    FootingDiagram as FootingDiagram,
    FootingEdge as FootingEdge,
    FootingSection as FootingSection,
)

__all__ = ["run", "ConcreteFooting", "ConcreteFootingCase", "Footing", "FootingBearing", "FootingCase", "FootingCheck",
           "FootingCut", "FootingDiagram", "FootingEdge", "FootingSection"]
