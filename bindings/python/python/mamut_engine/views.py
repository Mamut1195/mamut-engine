"""Lectura de results/1 por caso, nudo y elemento, sin copiar ni recalcular."""
from __future__ import annotations

from typing import Generic, Literal, Sequence, TypeVar, cast

from .types import (
    ResultBuckling_mode, ResultCase, ResultEnvelope, ResultMember, ResultMode, ResultNode,
    ResultParticipation, ResultShell,
)

_D = TypeVar("_D")
Force = Literal["N", "Vy", "Vz", "T", "My", "Mz"]


class _View(Generic[_D]):
    """Vista de un objeto del documento, disponible en data."""

    __slots__ = ("data",)

    def __init__(self, data: _D) -> None:
        self.data = data

    def __repr__(self) -> str:
        return f"{type(self).__name__}({self.data!r})"


class NodeResults(_View[ResultNode]):
    """Desplazamientos (m, rad) y reacciones (N, N·m) de un nudo, en ejes globales."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def displacements(self) -> tuple[float, ...]:
        """(Ux, Uy, Uz, Rx, Ry, Rz)."""
        return tuple(self.data["displacements"])

    @property
    def reactions(self) -> tuple[float, ...]:
        """(Fx, Fy, Fz, Mx, My, Mz)."""
        return tuple(self.data["reactions"])

    @property
    def ux(self) -> float:
        return self.data["displacements"][0]

    @property
    def uy(self) -> float:
        return self.data["displacements"][1]

    @property
    def uz(self) -> float:
        return self.data["displacements"][2]

    @property
    def rx(self) -> float:
        return self.data["displacements"][3]

    @property
    def ry(self) -> float:
        return self.data["displacements"][4]

    @property
    def rz(self) -> float:
        return self.data["displacements"][5]


class MemberResults(_View[ResultMember]):
    """Fuerzas internas de una barra o un resorte, en sus ejes locales."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def end_forces(self) -> tuple[float, ...]:
        """Acciones en los dos extremos, por nudo y GDL del elemento."""
        return tuple(self.data["end_forces_local"])

    @property
    def stations(self) -> list[tuple[float, tuple[float, ...]]]:
        """Secciones: (x/L, (N, Vy, Vz, T, My, Mz))."""
        return [(s["position"], tuple(s["forces_local"])) for s in self.data["stations"]]

    def range(self, force: Force) -> tuple[float, float]:
        """Mínimo y máximo de "N", "Vy", "Vz", "T", "My" o "Mz" a lo largo de la barra."""
        for extremes in self.data["extremes"]:
            if extremes["field"] == force:
                return extremes["min"]["value"], extremes["max"]["value"]
        raise KeyError(f"sin extremos de {force!r}; use N, Vy, Vz, T, My o Mz")


class ShellResults(_View[ResultShell]):
    """Fuerzas por metro de ancho de un elemento de muro o losa."""

    __slots__ = ()

    @property
    def id(self) -> int:
        return self.data["id"]

    @property
    def points(self) -> list[tuple[float, ...]]:
        """(Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy) en el centro y en las esquinas."""
        return [tuple(point["resultants"]) for point in self.data["points"]]


class CaseResults:
    """Resultados de un caso o combinación, buscados por id."""

    def __init__(self, data: ResultCase) -> None:
        self.data = data
        self._indices: dict[str, dict[int, object]] = {}

    def _find(self, key: str, id: int) -> object:
        # El índice se arma una vez: recorrer todos los nudos sigue siendo lineal.
        if key not in self._indices:
            items = cast("Sequence[dict[str, object]]", self.data.get(key, []))
            self._indices[key] = {cast(int, item["id"]): item for item in items}
        try:
            return self._indices[key][id]
        except KeyError:
            raise KeyError(f"no hay {id!r} en {key}") from None

    def node(self, id: int) -> NodeResults:
        """Resultados de un nudo; KeyError si no existe."""
        return NodeResults(cast(ResultNode, self._find("nodes", id)))

    def member(self, id: int) -> MemberResults:
        """Resultados de una barra o un resorte; KeyError si no existe."""
        return MemberResults(cast(ResultMember, self._find("members", id)))

    def shell(self, id: int) -> ShellResults:
        """Resultados de un elemento de muro o losa; KeyError si no existe."""
        return ShellResults(cast(ResultShell, self._find("shells", id)))

    @property
    def nodes(self) -> list[NodeResults]:
        return [NodeResults(node) for node in self.data["nodes"]]

    @property
    def members(self) -> list[MemberResults]:
        return [MemberResults(member) for member in self.data["members"]]

    @property
    def shells(self) -> list[ShellResults]:
        return [ShellResults(shell) for shell in self.data.get("shells", [])]


class Mode(_View[ResultMode]):
    """Modo de vibración, con forma normalizada a masa modal unitaria."""

    __slots__ = ()

    @property
    def period(self) -> float | None:
        """Periodo en s; None en un movimiento rígido."""
        return self.data["period"]

    @property
    def frequency_hz(self) -> float:
        return self.data["frequency_hz"]

    @property
    def shape(self) -> list[NodeResults]:
        return [NodeResults(node) for node in self.data["shape"]]

    @property
    def participation(self) -> list[ResultParticipation]:
        """Masa efectiva y acumulada, una entrada por dirección."""
        return self.data["participation"]


class BucklingMode(_View[ResultBuckling_mode]):
    """Modo de pandeo."""

    __slots__ = ()

    @property
    def factor(self) -> float:
        """Factor sobre el caso de referencia con el que pandea."""
        return self.data["eigenvalue"]

    @property
    def shape(self) -> list[NodeResults]:
        """Forma, sin magnitud física."""
        return [NodeResults(node) for node in self.data["shape"]]


class Envelope(_View[ResultEnvelope]):
    """Máximos de un espectro de respuesta; no son simultáneos."""

    __slots__ = ()

    @property
    def direction(self) -> list[float] | None:
        """Dirección; None en la combinación de todas."""
        return self.data["direction"]

    @property
    def nodes(self) -> list[NodeResults]:
        return [NodeResults(node) for node in self.data["nodes"]]

    @property
    def base_shear(self) -> float:
        """Cortante basal, N."""
        return self.data["base_shear"]
