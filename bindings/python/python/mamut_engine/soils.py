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

from ._standalone import run_alone
from .types import (InputConsolidation_drains, InputConsolidation_goal, InputConsolidation_lift,
                    InputConsolidation_secondary, InputGeo_parameter, ResultConsolidation_result, ResultSoil_result)


Origin = Literal["measured", "assumed", "correlated", "range"]
"""Medido, supuesto, de una correlación, o tomado de un intervalo típico."""


@dataclass(frozen=True)
class Datum:
    """Un número del suelo con su origen. Un número suelto entra como supuesto.

    El origen no cambia el cálculo: el resultado dice qué datos no se midieron."""

    value: float
    origin: Origin


@dataclass(frozen=True)
class Layer:
    """Estrato: espesor (m) y peso unitario (kN/m³) sobre y bajo el agua."""

    thickness: float
    gamma: float | Datum
    gamma_sat: float | Datum | None = None


@dataclass(frozen=True)
class Stress:
    """Tensiones verticales a una profundidad, en kPa; compresión positiva.

    assumed, correlated y range son los campos de todo el perfil con ese origen."""

    depth: float
    total: float
    pore_pressure: float
    effective: float
    assumed: tuple[str, ...] = ()
    correlated: tuple[str, ...] = ()
    range: tuple[str, ...] = ()


@dataclass(frozen=True)
class ClayLayer:
    """Estrato que consolida: espesor (m), mv (1/kPa), permeabilidad k (m/s) y coeficiente
    de consolidación cv (m²/s).

    Bastan dos de los tres: el otro sale de cv = k / (mv γw). kh es la permeabilidad
    horizontal (m/s), para los drenes, y secondary_ratio es Cα/(1 + e0), la deformación por
    compresión secundaria cada vez que el tiempo se multiplica por diez."""

    thickness: float | Datum
    mv: float | Datum | None = None
    k: float | Datum | None = None
    elements: int = 20
    cv: float | Datum | None = None
    kh: float | Datum | None = None
    secondary_ratio: float | Datum | None = None


@dataclass(frozen=True)
class Drains:
    """Drenes verticales desde la superficie hasta depth (m), que debe ser el final de un
    estrato o un nudo de su malla.

    La separación va en spacing, en triángulo o en cuadrado, o en influence, el diámetro del
    suelo de cada dren. El tamaño, en diameter o en band, ancho y grueso de una banda. smear es
    el diámetro alterado y cuántas veces menos permeable es; discharge, la capacidad del dren
    con gradiente 1 (m³/s), sin límite si falta."""

    depth: float
    spacing: float | None = None
    layout: Literal["triangle", "square"] = "triangle"
    influence: float | None = None
    diameter: float | None = None
    band: tuple[float, float] | None = None
    smear: tuple[float, float] | None = None
    discharge: float | None = None


@dataclass(frozen=True)
class Lift:
    """Carga (kPa) que se pone en línea recta entre dos tiempos (s), y se quita entre otros dos.

    embankment es medio ancho de la coronación, ancho de cada talud en planta y distancia del
    eje a la vertical que se estudia, en m: su tensión baja con la profundidad. Sin él no baja."""

    pressure: float | Datum
    placed: tuple[float, float]
    removed: tuple[float, float] | None = None
    embankment: tuple[float, float, float] | None = None


@dataclass(frozen=True)
class Consolidation:
    """Estado en un tiempo: asiento (m), grado medio y exceso de presión (kPa) por nudo.

    secondary es el asiento por compresión secundaria, aparte, y lift_stress la tensión de las
    cargas de lifts en cada nudo."""

    time: float
    settlement: float
    degree: float | None
    excess_pore_pressure: list[float]
    secondary: float | None = None
    lift_stress: list[float] | None = None


class ConsolidationStates(list[Consolidation]):
    """Un estado por tiempo pedido. goals tiene el tiempo (s) en que se cumple cada meta, None si
    no se cumple antes del último, y primary_end cuándo se da por acabada la primaria. assumed,
    correlated y range son los campos con ese origen."""

    goals: list[float | None]
    primary_end: float | None
    assumed: tuple[str, ...]
    correlated: tuple[str, ...]
    range: tuple[str, ...]


def _datum(value: float | Datum) -> InputGeo_parameter:
    # Lo que nadie ha declarado medido es supuesto.
    if isinstance(value, Datum):
        return {"value": float(value.value), "provenance": value.origin}
    return {"value": float(value), "provenance": "assumed"}


def _run(method: str, options: dict[str, Any]) -> dict[str, Any]:
    return cast("dict[str, Any]", run_alone(method, options).to_dict()["geotechnical"])


def vertical_stress(layers: Sequence[Layer], depths: Sequence[float], *,
                    water_depth: float | Datum | None = None,
                    water_unit_weight: float | Datum = 9.81) -> list[Stress]:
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
                   s["effective_vertical_kpa"], tuple(s["assumed_parameters"]),
                   tuple(s.get("correlated_parameters", ())), tuple(s.get("range_parameters", ())))
            for s in result["states"]]


def consolidation(layers: Sequence[ClayLayer], load: float | Datum, times: Sequence[float], *,
                  drainage: Literal["top", "bottom", "double"] = "double", max_step: float | None = None,
                  water_unit_weight: float | Datum = 9.81, drains: Drains | None = None,
                  lifts: Sequence[Lift] = (), goals: Sequence[InputConsolidation_goal] = (),
                  secondary: tuple[float, float] | None = None) -> ConsolidationStates:
    """Consolidación en una dimensión tras aplicar load (kPa) de una vez en el tiempo 0.

    drainage: "top", "bottom" o "double". times, en s y crecientes. Sin max_step, cada
    paso es un milésimo del último tiempo.

    lifts son cargas que se ponen y se quitan, además de load. goals pregunta cuándo se llega a
    un asiento, un grado o una tensión efectiva: {"settlement_m": 0.4}, {"degree": 0.9} o
    {"effective_stress_kpa": 60}; un grado es sobre el asiento final con las cargas del último
    tiempo. secondary es el tiempo desde el que cuenta la compresión secundaria y el grado con el
    que la primaria se da por acabada."""
    last = float(times[-1])
    options = {
        "layers": [{"thickness_m": _datum(layer.thickness),
                    **{name: _datum(value) for name, value in (
                        ("cv_m2_s", layer.cv), ("mv_per_kpa", layer.mv), ("k_m_s", layer.k),
                        ("kh_m_s", layer.kh), ("secondary_ratio", layer.secondary_ratio))
                       if value is not None},
                    "elements": layer.elements} for layer in layers],
        "water_unit_weight_kn_m3": _datum(water_unit_weight), "drainage": drainage,
        "history": [{"time_s": 0.0, "delta_stress_kpa": _datum(load)},
                    {"time_s": last, "delta_stress_kpa": _datum(load)}],
        "output_times_s": [float(t) for t in times], "theta": 1.0,
        "max_step_s": last / 1000 if max_step is None else float(max_step)}
    if drains is not None:
        options["drains"] = _drains(drains)
    if lifts:
        options["lifts"] = [_lift(lift) for lift in lifts]
    if goals:
        options["goals"] = list(goals)
    if secondary is not None:
        origin, degree = secondary
        options["secondary"] = InputConsolidation_secondary(
            origin_s=float(origin), primary_degree=float(degree))
    result = cast(ResultConsolidation_result, _run("consolidation1d", options))
    states = ConsolidationStates(
        Consolidation(s["time_s"], s["settlement_m"], s["mean_degree"],
                      s["excess_pore_pressure_kpa"], s.get("secondary_m"),
                      s.get("lift_stress_kpa")) for s in result["states"])
    states.goals = result.get("goals", [])
    states.primary_end = result.get("primary_end_s")
    states.assumed = tuple(result["assumed_parameters"])
    states.correlated = tuple(result.get("correlated_parameters", ()))
    states.range = tuple(result.get("range_parameters", ()))
    return states


def _drains(drains: Drains) -> InputConsolidation_drains:
    out: InputConsolidation_drains = {"depth_m": float(drains.depth)}
    if drains.spacing is not None:
        out["layout"], out["spacing_m"] = drains.layout, float(drains.spacing)
    if drains.influence is not None:
        out["influence_m"] = float(drains.influence)
    if drains.diameter is not None:
        out["diameter_m"] = float(drains.diameter)
    if drains.band is not None:
        out["band_m"] = [float(v) for v in drains.band]
    if drains.smear is not None:
        diameter, ratio = drains.smear
        out["smear"] = {"diameter_m": float(diameter), "permeability_ratio": float(ratio)}
    if drains.discharge is not None:
        out["discharge_m3_s"] = float(drains.discharge)
    return out


def _lift(lift: Lift) -> InputConsolidation_lift:
    out: InputConsolidation_lift = {
        "pressure_kpa": _datum(lift.pressure),
        "placed_s": [float(t) for t in lift.placed]}
    if lift.removed is not None:
        out["removed_s"] = [float(t) for t in lift.removed]
    if lift.embankment is not None:
        half, slope, offset = lift.embankment
        out["embankment"] = {"half_crest_m": float(half), "slope_m": float(slope),
                             "offset_m": float(offset)}
    return out
