# Bitácora de sala limpia · ENG-ANL-014

- Ticket / PR: MAM-1055, fuerzas de bandas y ejes propios de los grupos. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `strips` y `groups[].along` de `model` en `engine-input/1`; `strips` de cada caso en `results/1`; `strips` de `concrete_design.members` y `concrete_strips`.
- Fuentes permitidas usadas: `ENG-ANL-011.md`, `ENG-ANL-012.md`, `ENG-SEC-005.md`, `ENG-SEC-008.md` y `docs/AXES_CONVENTION.md`. No se abrió ninguna norma.
- Derivaciones propias: las de este documento, que son equilibrio.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/strips.rs`, `crates/engine-api/tests/concrete_walls.rs` y `bindings/python/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Corte de una banda

Cada elemento cumple `a_n = f_int,n − Σ f_carga,n`, con `a_n` la acción que el nudo `n` aplica sobre él, y está en equilibrio con sus cargas. Un plano normal al eje deja unos nudos del elemento a un lado y el resto al otro. La fuerza que cruza el plano es la suma de las acciones de los nudos de un lado, llevadas al punto del eje con `M + r × F` y giradas a los ejes locales. Es el corte de `ENG-ANL-011`, con cualquier dirección en vez de la vertical.

El resultado es la fuerza de la parte de más allá sobre la de antes: la cara positiva de una barra, con sus mismos signos.

- Justo antes del plano se suman los nudos que están en él o más allá, de los elementos que tienen alguno antes.
- Justo después, con signo contrario, los que están en él o antes, de los elementos que tienen alguno más allá.

La diferencia entre los dos son las cargas y apoyos aplicados en los nudos del plano, y lo que entra por los bordes de la banda. En una línea de nudos no se aproxima nada: `a_n` ya descuenta la carga repartida, así que cortante y momento siguen su diagrama exacto. Un plano entre nudos cuenta además las cargas que hay más allá de él: [ENG-ANL-023](ENG-ANL-023.md).

## 2. Ejes

`x` va de `from` a `to`, `z` es la parte de `orientation` normal a `x`, e `y = z × x`, como en una barra. Los momentos son respecto al eje y no al centroide de lo cortado, porque la sección que se compara tiene su origen en el eje.

Un grupo con `along` da sus fuerzas según `along`, `Z × along` y `Z`, respecto al mismo centroide.

## 3. Espectro

Las fuerzas son lineales en los desplazamientos. Se calculan en cada modo, ya en los ejes de la banda o del grupo, y se combinan como las de una barra, con sus filas de `concurrent`. Combinar primero según X e Y y girar después no es lo mismo: los máximos de las dos componentes no ocurren a la vez y su suma solo da una cota. Por eso un muro girado necesita sus ejes antes de combinar.

## 4. Comprobaciones

- Viga de acople de láminas con carga repartida y empuje: equilibrio de las seis fuerzas entre extremos y diagrama parabólico en cada línea de nudos, a 1e-7.
- Dos barras inclinadas en el espacio, una de ellas al revés: el diagrama de cada una, a 1e-7.
- Edificio de tres muros girado 0,6 rad, con espectro y gravedad: las mismas fuerzas en el grupo con `along` y en la banda que sin girar, a 1e-7.
- Muro de láminas girado, con espectro: el cortante del diseño es el del grupo en sus ejes, menor que la cota de X e Y.
- Una banda que es una barra da en `concrete_design` lo que la barra.

## 5. Límites

- Solo en 3D. El eje es recto y los planos, normales a él.
- El usuario elige los elementos de la banda: con un ancho menor, las fuerzas son menores.
- Con segundo orden, los cortes son los de la geometría sin deformar.
- En una franja de losa, `T` incluye los momentos torsores de su ancho. Repartirlos a la armadura es del diseño de losas.
