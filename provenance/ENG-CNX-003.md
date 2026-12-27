# Bitácora de sala limpia · ENG-CNX-003

- Ticket / PR: MAM-1055, las trece uniones de acero. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: los campos nuevos de `connections` en `engine-input/1` y en `results/1`, y lo que piden a `engine-connections`. Sigue a ENG-CNX-001 y ENG-CNX-002.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Consultado para saber qué pide la aplicación, sin copiar nada: `mamut-steel-connections`, solo los nombres de sus comprobaciones y su contrato de resultados.
- Revisor de sala limpia: PENDING.

Ninguna norma se nombra en el motor. Sus coeficientes son datos obligatorios de la entrada.

## 1. Todos los límites

`all_limits` hace que cada acción liste lo que ya se comparaba: demanda, resistencia, unidad y uso, que siempre es la demanda entre la resistencia. Un límite con varios efectos a la vez tiene unidad `1`, su demanda es la parte de la resistencia en uso y su resistencia es 1; detrás van sus partes, que no gobiernan solas. La fila de una unión por componentes puede agotar su resistencia antes que la unión, porque las demás siguen.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Los ejemplos de `connections` y `connection_design`, con y sin el campo | El mismo documento al quitar lo añadido | Ninguna |
| Dos tornillos con cortante y tracción, y una placa | Cuenta a mano de los cinco límites | 10⁻⁹ |
| El peor límite de cada comprobación en una estructura | Lo que gobierna y su combinación | 10⁻⁹ |

Pruebas en `crates/engine-api/tests/connection_limits.rs` y en `bindings/python/tests/test_structure.py`.
