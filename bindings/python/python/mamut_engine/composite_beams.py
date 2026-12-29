"""Vigas de dos partes cuyos conectores deslizan, como una losa sobre una viga de acero.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en composite_beams. Con units, los números que recibe y los resultados van en
ese sistema.
"""
from ._areas import composite_beams as run
from .section_views import (
    BeamPeak as BeamPeak,
    CompositeBeam as CompositeBeam,
    CompositeBeamLoad as CompositeBeamLoad,
    CompositeBeamPart as CompositeBeamPart,
    CompositeBeamStation as CompositeBeamStation,
    ConnectorStretch as ConnectorStretch,
)

__all__ = ["run", "BeamPeak", "CompositeBeam", "CompositeBeamLoad", "CompositeBeamPart",
           "CompositeBeamStation", "ConnectorStretch"]
