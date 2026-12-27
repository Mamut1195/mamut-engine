# Bitácora de sala limpia · ENG-GEO-020

- Ticket / PR: MAM-1055, lo que las aplicaciones calculaban por su cuenta en cimentaciones y muros. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `consolidation1d` con dos de sus tres propiedades y `breakdown` en `retainingWalls`.
- Fuentes permitidas usadas: ninguna nueva. Todo es equilibrio y las relaciones de [ENG-GEO-006](ENG-GEO-006.md), [ENG-GEO-010](ENG-GEO-010.md) y [ENG-GEO-014](ENG-GEO-014.md).
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, con las cuentas de la sección de cada pieza.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Consolidación con dos de tres propiedades

`cv = k/(mv·γw)` liga los tres datos de una capa. Con dos, el tercero es `cv = k/(γw·mv)`, `mv = k/(γw·cv)` o `k = cv·mv·γw`, y sale en `derived` con el índice de su capa. Con los tres sigue la comprobación de 1e-10, y con menos de dos, `ENG-E-0003`. La procedencia declarada no cambia: `assumed_parameters` solo nombra lo que dio quien llama.

Comprobado con `cv = 2,25`, `mv = 0,001`, `γw = 10`, `k = 0,0225`, quitando cada uno: el valor vuelve con menos de 1e-14 relativo, y el asiento, con menos de 1e-12. Los documentos con los tres datos dan la misma salida.
