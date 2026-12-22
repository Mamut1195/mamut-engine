# Bitácora de sala limpia · ENG-ELM-009

- Ticket / PR: MAM-1055, P-Delta y pandeo con muros y losas. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-22 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `element/1`; `shell.quad_elastic` implementa `geometric_stiffness`. La estructura de los esquemas no cambia: `pDelta` y `buckling.linear` aceptan `model.shells`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio, en especial `ENG-ELM-008`, `ENG-ANL-007` y `ENG-ANL-008`. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-elements-shell/tests/invariants.rs` y `crates/engine-api/tests/shells.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Rigidez geométrica

La parte cuadrática de la deformación de membrana es ½(∇uᵀ∇u + ∇vᵀ∇v + ∇wᵀ∇w). Su trabajo con las fuerzas N del estado de referencia es

`½ ∫ Σ_c [Nx c,x² + Ny c,y² + 2 Nxy c,x c,y] dA`, con c = u, v, w.

Los términos de u y v son los que hacen perder rigidez a un muro en su propio plano; con solo w, un núcleo no tendría P-Delta. Con los tres, la expresión no cambia al girar los ejes.

N se toma en cada punto de Gauss, del mismo cálculo que da los resultados. Los gradientes de u y v incluyen los modos internos con las amplitudes que resultan de K. Es la derivada, respecto a N, de la rigidez condensada K + Kg: el término que se omite es de segundo orden en N.

La carga por área no aparece en Kg de forma directa. Actúa a través de los desplazamientos de referencia.

## 2. Resultados en P-Delta

La gravedad y la carga lateral actúan juntas, como en `ENG-ANL-008`. Las resultantes salen de las deformaciones elásticas de la solución conjunta, así que siguen los ejes de la superficie deformada. El control de equilibrio por nudo usa K + Kg de cada lámina, con el límite de siempre.

## 3. Comprobaciones

**Placa apoyada, compresión en una y dos direcciones.** N_cr = min D k²/(α² + βb²)/(1 + D k/S), con k = α² + b², α = mπ/a, b = nπ/b₀ y β la relación entre las dos compresiones. El error es el mismo en 3×3 y 6×3 m: +9,3 %, +2,2 % y +0,54 % con 4, 8 y 16 elementos por cada 3 m si t = 0,02, y casi igual si t = 0,3. Baja a la cuarta parte al duplicar la malla. El motor da una carga mayor que la real, así que la malla importa: hacen falta unos 8 elementos por semionda para quedar a 2 %.

**Muro en voladizo en su plano** (12×1 m, ν = 0). P_cr = P_E/(1 + P_E/GA). El error es +1,2 %, +0,24 % y 0,00 % con 4, 8 y 16 elementos en una sola fila. Fuera de su plano es +2,6 %, +0,65 % y +0,16 %.

**P-Delta de ese muro.** Con k² = N/(EI ρ) y ρ = 1 − N/GA, el momento en la base es H tan(kL)/(kρ) y el desplazamiento, (M − HL)/N. Con 2×24 elementos el error es menor que 0,12 % para N igual a 0,1 y 0,5 de la carga crítica.

**Vuelco de edificios.** Se compara el momento de las reacciones con el de las cargas más el de la gravedad en su posición desplazada, en edificios de 5 y 20 pisos con losas, columnas y muros. La diferencia es como máximo 6e-5 del momento lateral. En edificios sin muros o de 20 pisos es del orden de 1e-4 del efecto P-Delta. En uno de 5 pisos con un núcleo en L sube a 9e-3 de ese efecto, que allí es menos del 1,2 % del momento lateral, y no baja al refinar. Se atribuye a los términos de la sección 4; no se aisló cada uno.

## 4. Límites

- Kg omite los momentos y cortantes de referencia, y la inercia del espesor (t²/12). Es el mismo criterio que en las barras.
- En una lámina alabeada, Kg usa el plano medio y no añade el giro de los brazos, que miden la altura del alabeo.
