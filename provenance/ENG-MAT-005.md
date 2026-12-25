# Bitácora de sala limpia · ENG-MAT-005

- Ticket / PR: MAM-1055, muros y losas no lineales. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `CrackedConcrete` en `engine-laws`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa. Que la fisura distribuida puede girar con la deformación y que su ablandamiento se ajusta al tamaño del elemento es conocimiento general.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-laws/tests/plane.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Ley

Tensión plana. Las direcciones principales de la tensión son las de la deformación, `ε1 ≥ ε2`, y en cada una la tensión es la de una curva de un eje, sin efecto de Poisson.

- Compresión: `σ = −fc·x(2 − x)`, `x = −ε/ec0`; recta de `fc` a `fcu`; residuo `fcu`.
- Tracción: `E·ε`, `E = 2fc/ec0`, hasta `ft`; recta hasta cero en `εu`.
- Descarga: recta al origen desde la mayor deformación alcanzada, un número para la tracción y otro para la compresión, los mismos en toda dirección.

Con `n` la dirección 1 y el giro `t`, la tangente es `σ1'·n1n1ᵀ + σ2'·n2n2ᵀ + G·ttᵀ`, con `G = (σ1 − σ2)/(2(ε1 − ε2))`, o la media de las pendientes entre 4 si las dos deformaciones son iguales. Es simétrica.

## 2. Malla

La fisura cabe en un elemento de tamaño `h`, la raíz de su área. La energía por superficie es `h·ft·εu/2 = Gf`, de donde `εu = 2Gf/(ft·h)`. Si `εu ≤ ft/E` la fisura soltaría más energía de la que gasta, y se rechaza con el tamaño máximo, `2Gf·E/ft²`. En compresión, la parte posterior a `ec0` se multiplica por `crushing_length/h`.

## 3. Comprobaciones

- Girar la deformación gira la tensión, en seis estados y tres historias: 1e-3 Pa. Tangente contra diferencias finitas: 1e-3 de `E`.
- Energía de la fisura en elementos de 0,1 y 0,5 m: 1e-4 de `Gf`. La fisura cerrada comprime por la curva virgen.

## 4. Límites

- La descarga al origen no deja deformación residual en el hormigón: gasta menos energía por ciclo que un ensayo.
- El daño de una diagonal también rebaja la otra, del lado seguro.
- La resistencia a compresión no baja con la fisuración transversal ni sube con el confinamiento. Quien llama puede bajar `fc`.
