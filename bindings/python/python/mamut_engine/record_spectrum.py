"""Espectro de respuesta de acelerogramas, con los amortiguamientos y periodos pedidos.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en record_spectra. Con units, los números que recibe y los resultados van en ese
sistema.
"""
from ._areas import record_spectrum as run
from .views import (
    RecordSpectrum as RecordSpectrum,
    SpectrumPoint as SpectrumPoint,
)

__all__ = ["run", "RecordSpectrum", "SpectrumPoint"]
