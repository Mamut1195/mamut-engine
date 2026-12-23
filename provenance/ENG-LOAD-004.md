# Bitácora de sala limpia · ENG-LOAD-004

- Ticket / PR: MAM-1055, peso propio y masa desde varios casos. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `engine-input/1` gana `cases[].self_weight`, `fibers.density` y `mass_source.additional_cases`, los tres opcionales. `element/1` gana `Element::self_weight` y `MemberLoad::Weight`. `results/1` no cambia.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa para este cálculo.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/self_weight.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Nota sobre la hoja de ruta: al buscar métodos para planificar, algunos resultados del buscador mostraron fragmentos que nombraban OpenSees y Stabileo. No se abrieron su código ni sus manuales, y nada de esos fragmentos se usa aquí.
- Revisor de sala limpia: PENDING.

## 1. Quién sabe el peso

Cada elemento da su propia carga para una gravedad `g`, un vector en ejes globales y m/s². El caso solo dice `g`: no conoce áreas ni espesores. Añadir un elemento obliga a decidir su peso, porque el valor por defecto del contrato es un error y no un cero.

| Elemento | Carga |
| --- | --- |
| Pórtico y viga sobre lecho | `ρ A g` por longitud, como una carga uniforme |
| Barra de fibras | `density` por el área de los rectángulos, por `g` |
| Lámina | `ρ t g` por área |
| Cercha | `ρ A g` por longitud, apartado 2 |
| Brazo rígido | nada: está dentro del nudo |
| Resorte | nada |

Esa carga entra en la misma lista que las demás del caso. Por eso combinaciones, P-Delta, pandeo, pushover y diagramas la tienen en cuenta sin código propio.

## 2. Cercha inclinada

Una cercha no admite carga transversal, porque no tiene rigidez a flexión. Su peso sí la tiene si no es vertical. Con `w = ρ A g` y eje unitario `d`:

- cada nudo recibe `w L/2`, que conserva la fuerza y, por simetría, el momento;
- dentro de la barra `N(x) = N_m + (w·d) L (1/2 − x/L)`, exacto por equilibrio del tramo;
- entre sus dos articulaciones la barra es isostática, y el equilibrio basta, sin inercia: `V(x) = w⊥ (L/2 − x)` y `|M(x)| = w⊥ x (L − x)/2`, con máximo `w⊥ L²/8`.

En 2D, y local es el eje girado 90°. En 3D, los ejes son los de un pórtico con orientación Z, o X si la barra es vertical, con la tolerancia que usa `Structure`. Los signos son los del pórtico.

El producto del axil por la flecha no entra, porque la cercha no conoce su inercia. En una barra muy esbelta y comprimida hay que modelarla como pórtico, partida en dos, con P-Delta.

`MemberLoad::Weight` separa este permiso del peso de la carga transversal que escribe el usuario, que se sigue rechazando.

## 3. Masa

`m = F·d̂ · factor / g` por nudo y por caso, y se suman los casos. El peso propio es una carga más del caso, y así da la masa de la estructura concentrada en los nudos. La mitad de una barra que llega a un apoyo queda en él.

La misma masa no puede entrar dos veces: se rechaza un caso repetido, `self_weight` en dos de los casos y `self_weight` con `masses_from_case`, que solo mira las cargas de nudo.

## 4. Comprobaciones

- Reacciones de una estructura con columna de brazo rígido, viga inclinada, losa inclinada y riostra, iguales al volumen a mano por densidad y gravedad.
- Viga inclinada con peso propio y con la carga uniforme equivalente: mismos resultados, bit a bit.
- Dos cerchas inclinadas colgadas, en 2D y 3D: `N(x)` y reacciones por estática.
- Cerchas inclinadas, horizontales y verticales con gravedad oblicua, contra el pórtico con los giros liberados: mismos axil, cortantes y momentos en cada estación.
- Frecuencia con masa desde `D + 0,25 L` igual a la de la masa puesta a mano.
