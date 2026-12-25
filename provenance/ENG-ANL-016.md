# Bitácora de sala limpia · ENG-ANL-016

- Ticket / PR: MAM-1055, cálculo no lineal en el espacio: solución de sistemas y pushover. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `TangentPlan` en `engine-assembly`, `FactorPlan` en `engine-linalg` y `NewtonSystem` en `engine-analysis`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa para esta pieza.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: en `crates/engine-assembly/tests/tangent_plan.rs` y las pruebas de Newton y pushover que ya existían.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Reutilizar el patrón entre iteraciones

En un cálculo no lineal cambian los números de la tangente, pero no dónde están. `TangentPlan` busca una sola vez el lugar de cada término de cada barra en el triángulo inferior reducido, con sus coeficientes si hay pisos rígidos. Ensamblar es después una suma. `FactorPlan` guarda el orden de eliminación y los bloques de la factorización mientras el patrón no cambie; si cambia, los calcula de nuevo. Ninguno de los dos cambia la solución: el orden de eliminación depende solo del patrón, y se comprueba comparando los desplazamientos bit a bit con los de una factorización nueva.

La suma se hace en otro orden que antes, así que los resultados no lineales anteriores pueden cambiar en el último dígito.

El residuo se reduce con la traspuesta de las restricciones: las fuerzas de un nudo que depende de un piso rígido pasan a su nudo maestro.
