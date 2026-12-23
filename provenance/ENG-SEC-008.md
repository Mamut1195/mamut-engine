# Bitácora de sala limpia · ENG-SEC-008

- Ticket / PR: MAM-1055, muros de hormigón armado por piso. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `walls` de `concrete_design` en `engine-input/1`; `concrete_walls` en `results/1`. `strength_toward`, `compression_depth`, `height` y `elastic_stresses` de `engine-design`.
- Fuentes permitidas usadas: `ENG-SEC-004.md`, `ENG-SEC-005.md`, `ENG-ANL-011.md`, `ENG-ANL-012.md` y `docs/AXES_CONVENTION.md`. No se abrió ninguna norma.
- Derivaciones propias: las de este documento, que son equilibrio.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/section.rs`, `crates/engine-api/tests/concrete_walls.rs` y `bindings/python/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Fuerzas

El corte de un grupo da lo que la parte de arriba aplica a la de abajo. Con el eje local `x` hacia arriba, esas son las fuerzas internas de una barra vertical. Si `y` es `along` y `z = Z × y`, entonces `N = F_Z`, `V_y = F·y`, `V_z = F·z`, `T = M_Z`, `M_y = M·y` y `M_z = M·z`. El momento pasa del centroide del corte al origen de la sección con `M + r × F`, con `r` del origen al centroide.

Desde ahí, un piso es una barra con dos estaciones, `x/L` 0 y 1, y la compara el mismo código que a las barras.

## 2. Espectro

Las filas de `concurrent` traen `N`, `M_X` y `M_Y` a la vez. El cambio de ejes y de origen es lineal, así que cada fila sigue siendo un estado posible. El cortante solo se conoce por sus extremos según X e Y; el de un eje girado se acota sumando el extremo que corresponde al signo de cada componente. Es exacto en muros paralelos a X o Y y conservador en los demás, salvo que el grupo tenga el mismo `along`: entonces el espectro ya combinó en esos ejes y es exacto (`ENG-ANL-014`).

La tracción que el cortante añade a las barras usa el mayor cortante de los dos extremos. Una fila de `maximum` puede ocurrir con el cortante de `minimum`, y emparejarla solo con el suyo dejaba el resultado algo bajo. Se corrigió también en las barras.

## 3. Zona comprimida

Los pisos impiden que el muro se doble fuera de la dirección en la que se mueve. Por eso se fija la dirección de la curvatura y no la del momento: el eje neutro es perpendicular a `sway`, y una sección asimétrica tiene momento en los dos ejes. Con el axil de cada caso y sin factores de reducción se resuelve el equilibrio, y `c = h_b ε_c / (ε_c − ε_b)`, con `h_b` la distancia de la cara a la barra más lejana. Si el axil supera la resistencia, `c` es todo el largo en compresión y cero en tracción.

`gross_compression` es la tensión elástica de la sección bruta, con su producto de inercia.

## 4. Esbeltez

Usa la de las barras, con el diagrama entre los dos niveles según sus cortantes y tres puntos intermedios. Con espectro no se conoce ese diagrama. En cada modo, sin cargas entre los niveles, las fuerzas varían en línea recta de uno a otro. Por eso cada estado intermedio está entre los de los dos niveles, y en los tres puntos se comparan todos ellos. El momento de segundo orden se calcula como si el mayor de los dos niveles fuera constante, con `M (cos k(h/2 − x)/cos(kh/2) − 1)`. Las dos cosas quedan del lado seguro.

## 5. Comprobaciones

- Muro en L girado en planta, con una barra por piso y cargas en todas las direcciones: igual que la misma barra en `members`, a 1e-8, con y sin esbeltez.
- La misma sección dibujada desde su esquina, con `origin`.
- Muro de láminas con carga excéntrica: fuerzas, cortante, torsión y tensión a mano.
- Zona comprimida y momento de una L hacia cada lado, con la suma de bloque y barras.
- Esbeltez con espectro: el momento en el centro contra esa fórmula, hecha a mano con las filas de los dos niveles.
- Con espectro, el grupo de una columna da lo que la columna; un muro girado, la cota de sus extremos.

## 6. Límites

- La sección resistente es la que se dé: no se calcula el ancho eficaz de las alas.
- Las secciones planas valen para muros esbeltos; un muro bajo o con aberturas trabaja con bielas.
- La torsión es alrededor del origen de la sección, no de su centro de cortante.
- Una viga de acople hecha con láminas se lee con una banda (`ENG-ANL-014`). Si es corta y alta, trabaja con bielas y las secciones planas no valen.
- No calcula cuánto confinar los bordes ni el factor del cortante: dependen de cada norma.
