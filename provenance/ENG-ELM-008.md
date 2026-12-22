# Bitácora de sala limpia · ENG-ELM-008

- Ticket / PR: MAM-1055, lámina plana de cuatro nudos para muros y losas. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-22 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `element/1`, con el rasgo nuevo `SurfaceElement` y la carga `MemberLoad::Surface`. `engine-input/1` acepta `model.shells` y `cases[].surface_loads`; `results/1` añade `shells`, solo si el modelo las tiene.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento. Las ideas de partida (modos incompatibles, giro normal y cortante interpolado desde los lados) son conocimiento general de elementos finitos, sin una fuente consultada.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-elements-shell/tests/invariants.rs` y `crates/engine-api/tests/shells.rs`. Además, un prototipo propio en Python, escrito antes que el código en Rust.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Formulación

**Plano medio.** La normal z es el producto vectorial de las diagonales. El plano pasa por el centro de los nudos. El eje x local es la proyección de `axis` o, si falta, la dirección entre los puntos medios de los lados 4-1 y 2-3. Un nudo a altura h sobre el plano se une a él con un brazo rígido: u = u_nudo − h θ×z.

**Membrana.** A los desplazamientos bilineales se suman por componente los modos 1−r² y 1−s². Sus derivadas usan el jacobiano del centro multiplicado por det J₀/det J, de modo que su integral es cero en cualquier cuadrilátero y una deformación constante no los activa. Se eliminan dentro del elemento con un sistema de 4×4.

**Giro normal.** La energía ½G t∫(θz − ½(v,x − u,y))² une el giro de los nudos a la rotación de la membrana, incluidos los modos internos. G es el módulo del material: no hay un factor que ajustar.

**Flexión.** Giros independientes, con curvaturas θy,x, −θx,y y θy,y − θx,x. El cortante a lo largo de cada lado se toma en su punto medio y se interpola linealmente hacia el lado opuesto. Así una placa delgada puede doblarse sin cortante. El factor de cortante es 5/6.

Todas las integrales usan 2×2 puntos de Gauss. Los resultados se calculan en esos puntos y se llevan al centro y a las esquinas con el campo bilineal que pasa por ellos.

**Material.** La ley `elastic` da E y G, como en `frame3d`, y ν = E/(2G) − 1. Un mismo material sirve para vigas, muros y losas. Se exige G > E/3, es decir, ν < 0,5.

**Cargas.** La fuerza por área se reparte con las funciones bilineales. No se añade el peso propio. `rho` no entra en la masa del sistema, igual que en las barras: la masa viene de los nudos o de un caso de carga.

## 2. Resultados en combinaciones y equilibrio

La lámina no tiene cargas que cambien sus fuerzas internas para un desplazamiento dado, así que sus resultados son lineales en los desplazamientos y se combinan punto por punto. Las fuerzas K u − f de cada lámina entran en el mismo control de equilibrio por nudo que las barras.

## 3. Comprobaciones

**Placa apoyada.** Con bordes que no giran sobre su normal, w = Σ p_mn/(D k²)·(1 + D k/S), con k = (mπ/a)² + (nπ/b)², D = E t³/12(1−ν²), S = (5/6)G t y p_mn = 16q/(π² m n) para m y n impares. Los momentos son Σ p_mn(α² + νβ²)/k² y su simétrico. Placa de 6×4 m, ν = 0,2, error en el centro:

| Malla | w, t = 0,5 | w, t = 0,02 | Mx, t = 0,15 | My, t = 0,15 |
| --- | --- | --- | --- | --- |
| 4×4 | −1,83 % | −2,16 % | +4,40 % | −2,48 % |
| 8×8 | −0,47 % | −0,56 % | +0,68 % | −0,56 % |
| 16×16 | −0,12 % | −0,14 % | +0,15 % | −0,14 % |
| 32×32 | −0,03 % | −0,03 % | +0,04 % | −0,03 % |

No hay bloqueo al reducir el espesor.

**Periodo.** La primera frecuencia de esa placa cumple ω² = D k²/(1 + D k/S)/(masa por área). El motor queda a menos de 1 % con 8×8 y masa concentrada.

**Muro en voladizo**, frente a FH³/3EI + FH/(5/6 G A). El de 9×3 m tiene ν = 0,2:

| Lados interiores | 3×1 | 6×2 | 12×4 | 24×8 |
| --- | --- | --- | --- | --- |
| Rectos | −3,9 % | −2,3 % | −0,9 % | −0,3 % |
| Inclinados ±0,25 del ancho del elemento | −8,9 % | −3,1 % | −1,0 % | −0,3 % |
| Inclinados ±0,5 | −20,4 % | −5,3 % | −1,2 % | −0,4 % |

**Prototipo.** Una malla de 4×3 alabeada, con nudos y cargas al azar, da los mismos desplazamientos que el prototipo con 3e-13 de diferencia relativa.

## 4. Límites

- Una tira muy esbelta doblada en su plano se bloquea si sus elementos son trapecios. Con 30:1 y 6 elementos rectos el error es −0,7 %; con los lados inclinados 0,1 del largo es −87 % y no baja de 7 % hasta 24×4. Para vigas y dinteles esbeltos hay que usar barras o rectángulos.
- No tiene rigidez geométrica: `pDelta` y `buckling.linear` rechazan modelos con láminas con `ENG-E-0013`. `nonlinearStatic` también.
- Es isótropa, lineal y de espesor constante. No admite temperatura, presión variable ni triángulos.
- El espectro no combina resultantes de láminas, como tampoco fuerzas de barra: da desplazamientos y reacciones.
