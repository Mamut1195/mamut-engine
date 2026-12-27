# Bitácora de sala limpia · ENG-GEO-029

- Ticket / PR: MAM-1055, interacción dinámica entre el suelo y la estructura. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `base_springs::{Base::dynamic, Dynamic, Damping}` y `soil_structure` de `engine-geo`, método `soilStructure` y `model.base_springs`.
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: un ejemplo publicado y la solución exacta de una masa con partes en serie, en `crates/engine-geo/tests/soil_structure.rs`; los modos de una columna sobre los mismos resortes, en `crates/engine-api/tests/soil_structure.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| NIST GCR 12-917-21, *Soil-Structure Interaction for Building Structures* (2012), ecs. 2-7, 2-10, 2-11, 2-13 y 2-15, tablas 2-3a y 2-3b, y ejemplo del edificio de Walnut Creek, tablas 7-10, 7-11 y 7-13 | Modificadores de rigidez, amortiguamiento por radiación, alargamiento del periodo, mezcla de amortiguamientos y comprobación. |
| [ENG-GEO-013](ENG-GEO-013.md) | La rigidez estática, de las tablas 2-2a y 2-2b del mismo informe. |

Pais y Kausel (1988), Wolf (1985), Givens (2013) y Maravas y otros (2007) no se leyeron: se citan por el informe.

## 1. Suelo que vibra

`a0 = ω·B/Vs`, con `B` medio lado corto y `Vs = √(G/ρ)`. Las expresiones están en el código tal como las imprimen las tablas 2-3a y 2-3b. `ψ = √(2(1 − ν)/(1 − 2ν))`, hasta 2,5.

- Con la base en la superficie se usa la tabla 2-3a, y con profundidad, la 2-3b. En el giro alrededor del lado largo no coinciden cuando la profundidad tiende a cero, salvo en un cuadrado: una pone `2,2 − 0,4/(L/B)³` y la otra `1,8/(1 + 1,75(L/B − 1))`. Se deja el salto de la fuente.
- El amortiguador es `c = 2·k·(β + βs)/ω`, con el `k` de esa frecuencia y el amortiguamiento `βs` del suelo.

## 2. Estructura de una masa

Con la base fija, `k = m(2π/T)²`. Una fuerza en la masa la mueve `F/k + F/kx + F·h²/kθ`, así que `T̃/T = √(1 + k/kx + k·h²/kθ)`.

`βf = [(T̃/T)² − 1]/(T̃/T)²·βs + βx/(T̃/Tx)² + βθ/(T̃/Tθ)²` y `β0 = βf + βi/(T̃/T)ⁿ`, con `n = 2`, o 3 si el amortiguamiento de la estructura es viscoso. Los exponentes del suelo son 2, como pide el informe.

`Tx` y `Tθ` son los periodos con solo ese movimiento, luego `1/(T̃/Tx)² = (k/kx)/(T̃/T)²`: cada parte cuenta por la energía que guarda. Es como está escrito en el código.

El suelo se toma a la frecuencia de `T̃`, por iteración hasta 1e-12.

## 3. Resortes en el modelo

`model.base_springs` se convierte, al leer el documento, en seis `spring.linear` con ids seguidos. Después son resortes como los demás: ningún método cambia. `foundations.base_springs` sigue solo informando, porque el nudo de una zapata pide un apoyo.

## 4. Comprobaciones

| Prueba | Referencia | Error |
| --- | --- | --- |
| Losa de 11,6 por 25,6 m, rigideces `x`, `y`, `z`, `xx`, `yy` | tabla 7-13 | menos de 0,7 % |
| Radiación en `x`, `y` y `z` | 0,057, 0,053 y 0,111 | menos de 1 % |
| Radiación en `xx` y `yy` | 0,005 y 0,002 | 0,0040 y 0,0020; la tabla tiene una cifra |
| Masa sobre su suelo, blando y con mucha radiación (`βx` = 0,17) | partes con rigidez compleja en serie | periodo, menos de 1 %; amortiguamiento, 5 y 7 % por encima |
| La misma, con suelo veinte veces más rígido | la misma | 0,1 % y 1 % |
| Periodo del método y primer modo de una columna sobre `base_springs` | uno contra otro | menos de 1e-6 |

**El ejemplo no usa la profundidad que dice.** El texto da `D = 4,3 m`. Con ella los factores de la tabla 2-2b son 1,29, 2,08 y 1,78, y la tabla 7-13 imprime 1,22, 1,70 y 1,54. Los tres factores, y las tres radiaciones, salen con 3,05 m, 10 pies. La prueba usa 3,05 m y lo dice.

**La suma de amortiguamientos** quita los productos de dos, como avisa el informe. Con mucha radiación da de más, del lado inseguro. Con `βx` = 0,17 es un 5 a 7 %.

## 5. Límites

- Semiespacio de un solo material. Sobre roca a poca profundidad la rigidez es mayor y la radiación casi desaparece por debajo de la frecuencia del suelo; el motor no lo sabe.
- El `G` del suelo es el de la deformación del sismo y lo da quien llama. No hay iteración con ella ni reducción por norma.
- No hay interacción cinemática: el movimiento del terreno no se filtra por el tamaño ni por la profundidad de la base.
- La estructura es una masa, y la de la cimentación no cuenta. Un edificio va con la masa de su modo y su altura eficaz, o entero en el modelo con `base_springs`.
- En un modelo el suelo tiene una sola rigidez, la de la frecuencia que se pida: la iteración con el periodo la hace quien llama. Los amortiguadores no se ponen solos.
- Sin acoplamiento entre el deslizamiento y el giro de una base profunda, como en ENG-GEO-013.
- Rectángulo rígido. No hay pilotes: su rigidez dinámica pide otras fuentes.
