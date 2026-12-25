"""Lectura de lo que stagedConstruction da además de los casos, en las unidades de los resultados."""
from __future__ import annotations

from dataclasses import dataclass

from .types import ResultStaged_result
from .views import CaseResults, _View


@dataclass(frozen=True)
class StagedTendon:
    """Tendón cortado en cuerdas. places: distancia de los dos extremos de cada una sobre su línea.
    parts: barra o lámina que la contiene. stressed: fuerza tras tesar. elongation: alargamiento
    del acero en los gatos, sin el acortamiento de la estructura; None con una fuerza dada."""

    id: str
    places: list[tuple[float, float]]
    parts: list[int]
    stressed: list[float]
    elongation: float | None


@dataclass(frozen=True)
class ColumnLevel:
    """Nudo de una columna. before: lo que había bajado el nivel de debajo cuando se construyó este.
    after: lo que baja este desde entonces. differential: after menos el de la columna de
    referencia. raised: cuánto más alto hay que construirlo. longer: cuánto más larga hay que
    hacer la columna de debajo."""

    node: int
    stage: str
    before: float
    after: float
    differential: float
    raised: float
    longer: float


class Staged(_View[ResultStaged_result]):
    """Fuerzas de los tendones, acortamiento de las columnas y cambios de cada etapa."""

    __slots__ = ()

    def tendon_forces(self, stage: str, tendon: str) -> list[float]:
        """Fuerza de cada cuerda al final de una etapa; KeyError si aún no está tesado."""
        for found in self.data["stages"]:
            if found["id"] == stage:
                for t in found.get("tendons", []):
                    if t["id"] == tendon:
                        return [self._value(f, "force") for f in t["forces"]]
        raise KeyError(f"no hay fuerzas de {tendon!r} en {stage!r}")

    def change(self, stage: str) -> CaseResults:
        """Lo que cambia en una etapa, con el tiempo desde la anterior; exige changes=True."""
        for found in self.data["stages"]:
            if found["id"] == stage and "change" in found:
                return CaseResults(found["change"], self._scale)
        raise KeyError(f"no hay cambio de {stage!r}")

    def load(self, stage: str) -> tuple[float, float, float]:
        """Suma de las cargas que actúan en una etapa, en ejes globales."""
        for found in self.data["stages"]:
            if found["id"] == stage:
                x, y, z = (self._value(f, "force") for f in found["load"])
                return x, y, z
        raise KeyError(f"no hay etapa {stage!r}")

    @property
    def tendons(self) -> dict[str, StagedTendon]:
        """Cada tendón por su id."""
        found = {}
        for t in self.data.get("tendons", []):
            elongation = t["elongation"]
            found[t["id"]] = StagedTendon(
                t["id"],
                [(self._value(a, "length"), self._value(b, "length")) for a, b in t["places"]],
                t["parts"], [self._value(f, "force") for f in t["stressed"]],
                None if elongation is None else self._value(elongation, "length"))
        return found

    @property
    def columns(self) -> dict[str, list[ColumnLevel]]:
        """Niveles de cada columna, del más bajo al más alto."""
        return {c["id"]: [
            ColumnLevel(row["node"], row["stage"], self._value(row["before"], "length"),
                        self._value(row["after"], "length"),
                        self._value(row["differential"], "length"),
                        self._value(row["raised"], "length"), self._value(row["longer"], "length"))
            for row in c["levels"]] for c in self.data.get("columns", [])}
