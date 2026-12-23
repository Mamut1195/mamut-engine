# Bitácora de sala limpia · ENG-ANL-013

- Ticket / PR: MAM-1055, P-Delta de cada combinación de cargas. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: método `pDeltaCombinations` de `engine-input/1`, con `tolerance` y `max_iterations`. `results/1` conserva la estructura de `combinations` y gana un informe por combinación en `convergence`. `pDelta` no cambia.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio, en especial `ENG-ANL-003`, `ENG-ANL-007` y `ENG-ANL-008`. No se abrió ningún libro, artículo ni página externa.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/pdelta_combinations.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Ecuación

Para cada combinación, con sus factores γ,

`(K + Kg(u)) u = Σ γ F`,

donde Kg usa el axil elástico de cada barra, o la membrana de cada lámina, con los desplazamientos `u` de esa misma solución, sus cargas y su temperatura. `ENG-ANL-003` usa el axil de un caso de gravedad: el vuelco lateral, que comprime unas columnas y descarga otras, no entraba. Los desplazamientos prescritos actúan una vez.

Los ejes y los materiales no cambian, así que los giros deben ser pequeños. Como la ecuación no es lineal, los resultados no se suman: cada combinación necesita su solución.

## 2. Iteración

1. `u` lineal, con la factorización de K, que es la misma para todas.
2. Se factoriza `K + Kg(u)`. Su inercia da la estabilidad: un autovalor negativo significa que la combinación hace pandear la estructura.
3. Se corrige `u` con el residuo de la ecuación, calculado cada vez con el Kg nuevo, y esa factorización.
4. Si Kg se aleja de la factorizada más de un 1 % de su mayor término, se vuelve al paso 2. Así la inercia siempre es la de una matriz a menos de un 1 % de la final.

La corrección `δ` se mide como `√(δᵀr / uᵀ(K+Kg)u)`, su energía sobre la de la solución. No tiene unidades y no necesita escalas para comparar metros con radianes.

Al converger se fija Kg y se corrige `u` hasta el redondeo. Las fuerzas de barra se recuperan con `ENG-ANL-008`, cuyo balance nodal exige 1e-9, con los desplazamientos que formaron ese Kg como referencia.

La iteración de `ENG-ANL-003` no converge con tracciones grandes, porque deja Kg en el lado derecho. Esta la lleva en la matriz y no tiene ese límite.

## 3. Comprobaciones

- **Viga-columna.** Voladizo de ocho barras a 0,1 y 0,5 de su carga crítica, y en tracción a 30 veces ese valor, donde `pDelta` no converge. Momento en la base contra `H tan(kL)/k`, con error menor que 2e-6, y contra `H/k` en tracción.
- **Dos barras articuladas.** La carga lateral comprime una y tracciona la otra. El sistema de dos incógnitas se resuelve aparte en la prueba. Coinciden dentro de la tolerancia pedida, y el axil de la gravedad sola da más de un 1 % de diferencia.
- **Vuelco de un edificio.** Marco 3D de 12 pisos con diafragmas y amplificación 1,28. Sin giro de planta, las reacciones equilibran las cargas en su sitio desplazado con error de redondeo.
- **Frente al axil de gravedad.** En ese edificio con cargas desiguales, `pDelta` da el desplazamiento del último piso con un 0,15 % de diferencia y el mayor momento de la base un 4 % menor.

## 4. Lo que la teoría deja fuera

Kg solo contiene axiles. Si la planta gira, los extremos de una viga se separan de lado una distancia Δ y su cortante V produce un momento V·Δ que no está en la ecuación. En el edificio anterior, con un giro de 0,0076 rad, el vuelco no cierra por 375 426,611 N·m, y la suma de V·Δ de todas las barras da 375 426,611 N·m: es todo lo que falta. Es un 0,5 % del momento de todas las cargas laterales, y un 3,8 % de su componente menor, sobre X, que es donde aparece. Tampoco entra la carga lateral por el acortamiento vertical.

Una barra comprimida con carga en su longitud conserva el error de `ENG-ANL-008`, §4. `member_parts` la divide por dentro (`ENG-ELM-011`).

## 5. Coste

Edificio de 20 pisos y 3405 nudos, un núcleo: 17 combinaciones en 40 s, unos 2,4 s cada una, con cuatro correcciones. El estático de las mismas combinaciones tarda 8 s.
