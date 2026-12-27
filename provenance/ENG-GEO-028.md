# Bitácora de sala limpia · ENG-GEO-028

- Ticket / PR: MAM-1055, pandeo y esbeltez de un pilote con un tramo fuera del terreno. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `pile::bending::{Pile::buckling, Buckling}` de `engine-geo` y `buckling` en un pilote de `piles`.
- Fuentes permitidas usadas: ninguna nueva. La ecuación es la de [ENG-GEO-017](ENG-GEO-017.md), §4, y el resto se deduce abajo.
- Derivaciones propias: todas.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: soluciones exactas, en `crates/engine-geo/tests/pile_bending.rs`; `crates/engine-api/tests/piles.rs` para la conexión.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Qué faltaba

El límite escrito en ENG-GEO-017 decía que el hormigón de un pilote no cuenta la esbeltez del tramo fuera del terreno. Con curvas p-y eso ya no era cierto del todo: `lateral` y los grupos resuelven `(EI·y'')'' + P·y'' + p = 0`, así que sus momentos llevan la compresión sobre la deformada en toda la longitud. Faltaban la carga crítica, la longitud eficaz y la esbeltez, que piden las normas para decidir y para acotar. Se corrige el límite.

## 2. Carga crítica

El terreno es lineal: la rigidez secante de cada curva p-y en un desplazamiento que da quien llama, igual a todas las profundidades. No se toma la tangente inicial porque en una arcilla blanda (`p` con la raíz cúbica de `y`) es infinita y su tabla daría un número que depende de sus puntos.

Con ese terreno la energía es `½·u'(K − P·G)u`. `Pcr` es la menor `P` con la que `K − P·G` deja de ser definida positiva. Se busca por bisección con la misma factorización `LDLᵀ` del pilote, que lo detecta en un pivote no positivo. No hace falta el modo ni un cálculo de valores propios.

`Le = π·√(EI/Pcr)`, con la rigidez del primer tramo, y la esbeltez es `Le/√(I/A)`.

## 3. Comprobaciones

Exacta: en el tramo libre `y = a + b·z + c·sen αz + d·cos αz` con `α² = P/EI`; en el terreno, las cuatro raíces de `EI·r⁴ + P·r² + k = 0`. Cabeza, continuidad de `y`, `y'`, `M` y `V`, y punta libre dan un determinante de 8 por 8. La carga es su primer cero. `EI = 60 MN·m²`:

| k, MN/m² | Fuera, m | Dentro, m | Cabeza | Pcr exacta, kN | Le / tramo libre |
| --- | --- | --- | --- | --- | --- |
| 20 | 5 | 12 | libre | 3131,67 | 2,75 |
| 20 | 5 | 12 | fija y sujeta | 34 621,6 | 0,83 |
| 5 | 3 | 6 | fija, se mueve | 14 724,0 | 2,11 |
| 5 | 8 | 10 | gira, sujeta | 10 284,4 | 0,95 |

El motor queda a menos de 1e-6 con 100 elementos. Un muelle en la cabeza da un valor entre el de la libre y el de la fija, y un terreno agotado, uno menor.

## 4. Límites

- La compresión es constante a lo largo del pilote. El rozamiento la baja, así que el valor queda del lado seguro; el peso del pilote no se suma.
- Es la carga de un pilote elástico, recto y perfecto, sin factor. La falta de verticalidad se da como un momento o una fuerza lateral en `lateral`. La fisuración, en `inertia`.
- La punta es libre. No hay empotramiento en roca salvo el que den las curvas.
- Es de un pilote. El pandeo conjunto de un grupo que se mueve no se calcula: hay que tomar `held = false`, y `p_multiplier` para el efecto de los demás en el terreno.
- Con rigideces en números, los grupos siguen sin segundo orden.
