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
- Descarga: recta al origen desde la mayor deformación alcanzada, un número para la tracción y otro para la compresión, los mismos en toda dirección. La mayor alcanzada incluye la del propio punto: si crece la tracción en las dos direcciones principales, `σ2 = σ(ε1)/ε1 · ε2`. Así el estado aceptado, leído otra vez, da la misma tensión, y la respuesta no depende del número de pasos.

Con `n` la dirección 1 y el giro `t`, la tangente es `σ1'·n1n1ᵀ + σ2'·n2n2ᵀ + G·ttᵀ`, con `G = (σ1 − σ2)/(2(ε1 − ε2))`, o la media de las pendientes entre 4 si las dos deformaciones son iguales. Es simétrica.

Cuando el daño crece con deformaciones del mismo signo en las dos direcciones, `∂σ2/∂ε1 = ε2·(σ1' − σ1/ε1)/ε1`, y `∂σ1/∂ε2 = 0`. La derivada no es simétrica; la tangente lleva su parte simétrica.

**Rigidez sin ablandamiento.** Donde `σ' < 0` se cambia por la recta al origen, `σ/ε`. Con las dos deformaciones en tracción `σ1/ε1 = σ2/ε2`, de modo que `G` tampoco es negativa y la matriz nunca lo es. En las curvas de la ley `σ/ε` no crece con `ε`. Entonces la parábola `½(σ0/ε0)ε²`, más una constante, queda por encima de la energía `∫σ dε` y la toca en `ε0`: ir a su mínimo nunca aumenta la energía.

## 2. Malla

La fisura cabe en un elemento de tamaño `h`, la raíz de su área. La energía por superficie es `h·ft·εu/2 = Gf`, de donde `εu = 2Gf/(ft·h)`. Si `εu ≤ ft/E` la fisura soltaría más energía de la que gasta, y se rechaza con el tamaño máximo, `2Gf·E/ft²`. En compresión, la parte posterior a `ec0` se multiplica por `crushing_length/h`.

## 3. Comprobaciones

- Girar la deformación gira la tensión, en siete estados y tres historias: 1e-3 Pa. Tangente contra la parte simétrica de las diferencias finitas: 1e-3 de `E`.
- Tracción y compresión que crecen en las dos direcciones hasta el ablandamiento: la misma tensión en 1 paso, en 50 y al leer otra vez el estado aceptado, a 1 Pa. Hasta el 2026-12-26 la dirección menor seguía su propia curva en el primer cálculo y la historia de la mayor en el siguiente.
- Energía de la fisura en elementos de 0,1 y 0,5 m: 1e-4 de `Gf`. La fisura cerrada comprime por la curva virgen.

## 4. Límites

- La descarga al origen no deja deformación residual en el hormigón: gasta menos energía por ciclo que un ensayo.
- El daño de una diagonal también rebaja la otra, del lado seguro.
- La resistencia a compresión no baja con la fisuración transversal ni sube con el confinamiento. Quien llama puede bajar `fc`.
