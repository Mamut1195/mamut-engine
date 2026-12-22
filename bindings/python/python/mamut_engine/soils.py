"""Cálculos de suelos sueltos, sin crear una estructura. Profundidad positiva hacia abajo.

Unidades: m, s, kN/m³ y kPa. Los métodos son los experimentales soilProfile y
consolidation1d de run.

    from mamut_engine import soils
    clay = soils.Layer(thickness=5, gamma=18, gamma_sat=20)
    soils.vertical_stress([clay], depths=[0, 5], water_depth=1)[1].effective
"""
from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Literal, Sequence, cast

from .facade import run
from .types import ModelDocument, ResultConsolidation_result, ResultSoil_result


@dataclass(frozen=True)
class Layer:
    """Estrato: espesor (m) y peso unitario (kN/m³) sobre y bajo el agua."""

    thickness: float
    gamma: float
    gamma_sat: float | None = None


@dataclass(frozen=True)
class Stress:
    """Tensiones verticales a una profundidad, en kPa; compresión positiva."""

    depth: float
    total: float
    pore_pressure: float
    effective: float


@dataclass(frozen=True)
class ClayLayer:
    """Estrato que consolida: espesor (m), mv (1/kPa) y permeabilidad k (m/s).

    El coeficiente de consolidación es cv = k / (mv γw)."""

    thickness: float
    mv: float
    k: float
    elements: int = 20


@dataclass(frozen=True)
class Consolidation:
    """Estado en un tiempo: asiento (m), grado medio y exceso de presión (kPa) por nudo."""

    time: float
    settlement: float
    degree: float | None
    excess_pore_pressure: list[float]


def _datum(value: float) -> dict[str, Any]:
    # El contrato distingue medido de supuesto; aquí nadie lo ha declarado medido.
    return {"value": float(value), "provenance": "assumed"}


def _run(method: str, options: dict[str, Any]) -> dict[str, Any]:
    empty: dict[str, Any] = {key: [] for key in (
        "nodes", "members", "sections", "laws", "supports", "masses")}
    document = {"schema": "engine-input/1", "units": "SI", "model": {"axes": "Z-up", **empty},
                "cases": [], "combinations": [],
                "analyses": [{"method": method, "options": options}],
                "options": {"allow_experimental": True}}
    results = run(cast(ModelDocument, document))
    return cast("dict[str, Any]", results.to_dict()["geotechnical"])


def vertical_stress(layers: Sequence[Layer], depths: Sequence[float], *,
                    water_depth: float | None = None,
                    water_unit_weight: float = 9.81) -> list[Stress]:
    """Tensión total, presión de agua y tensión efectiva a cada profundidad.

    Sin water_depth, el perfil está seco."""
    bottom = sum(layer.thickness for layer in layers)
    options = {
        "layers": [{"thickness_m": float(layer.thickness), "gamma_kn_m3": _datum(layer.gamma),
                    **({} if layer.gamma_sat is None
                       else {"gamma_sat_kn_m3": _datum(layer.gamma_sat)})}
                   for layer in layers],
        "groundwater_depth_m": _datum(bottom if water_depth is None else water_depth),
        "water_unit_weight_kn_m3": _datum(water_unit_weight),
        "depths_m": [float(z) for z in depths]}
    result = cast(ResultSoil_result, _run("soilProfile", options))
    return [Stress(s["depth_m"], s["total_vertical_kpa"], s["pore_pressure_kpa"],
                   s["effective_vertical_kpa"]) for s in result["states"]]


def consolidation(layers: Sequence[ClayLayer], load: float, times: Sequence[float], *,
                  drainage: Literal["top", "bottom", "double"] = "double", max_step: float | None = None,
                  water_unit_weight: float = 9.81) -> list[Consolidation]:
    """Consolidación en una dimensión tras aplicar load (kPa) de una vez en el tiempo 0.

    drainage: "top", "bottom" o "double". times, en s y crecientes. Sin max_step, cada
    paso es un milésimo del último tiempo."""
    last = float(times[-1])
    options = {
        "layers": [{"thickness_m": _datum(layer.thickness),
                    "cv_m2_s": _datum(layer.k / (layer.mv * water_unit_weight)),
                    "mv_per_kpa": _datum(layer.mv), "k_m_s": _datum(layer.k),
                    "elements": layer.elements} for layer in layers],
        "water_unit_weight_kn_m3": _datum(water_unit_weight), "drainage": drainage,
        "history": [{"time_s": 0.0, "delta_stress_kpa": _datum(load)},
                    {"time_s": last, "delta_stress_kpa": _datum(load)}],
        "output_times_s": [float(t) for t in times], "theta": 1.0,
        "max_step_s": last / 1000 if max_step is None else float(max_step)}
    result = cast(ResultConsolidation_result, _run("consolidation1d", options))
    return [Consolidation(s["time_s"], s["settlement_m"], s["mean_degree"],
                          s["excess_pore_pressure_kpa"]) for s in result["states"]]
