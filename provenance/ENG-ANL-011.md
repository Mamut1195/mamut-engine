# Bitácora de sala limpia · ENG-ANL-011

- Ticket / PR: MAM-1055, resultados por piso. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `engine-input/1` gana `model.stories` y `model.groups`, y `results/1` gana `stories` en la raíz y en cada caso, los cuatro opcionales. `element/1` gana `Element::initial_loads`, con un valor por defecto.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa para este cálculo.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/stories.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Quién sabe de pisos

Un piso es el espacio entre dos alturas, Z en 3D e Y en 2D. Un grupo es una lista de barras, resortes y láminas, como un muro. El módulo `stories` del análisis lee las acciones de extremo que ya equilibran los nudos. Los elementos no conocen los pisos: uno nuevo entra sin escribir nada.

Dos alturas a menos de 1 mm son el mismo nivel. Los pisos pueden solaparse, como en dos torres.

## 2. Fuerza que cruza un nivel

Un elemento cruza un nivel si tiene nudos a los dos lados. En el nivel inferior se cuentan sus nudos a esa altura o por debajo. En el superior, los que están a esa altura o por encima.

Sea `q` la acción de los nudos sobre el elemento, `q = f_int − Σ f_carga`, en ejes globales. La fuerza que lo de arriba aplica sobre lo de abajo es:

- en el nivel superior, `Σ q` de los nudos de arriba;
- en el nivel inferior, `−Σ q` de los nudos de abajo.

La gravedad sale negativa y una carga lateral conserva su signo. El corte pasa justo encima del nivel inferior y justo debajo del superior, así que la carga de un nivel cuenta en el piso de abajo. Cada valor es lineal en la respuesta, y combinaciones, P-Delta e instantes de un sismo se superponen como cualquier otro resultado.

En una barra que atraviesa el nivel sin nudo en él, la suma es la de su extremo. La carga que lleva entre el nivel y ese extremo no se separa. Los pisos deben tener nudos en sus niveles; un nivel sin ningún nudo es un error.

## 3. Punto de los momentos

Los momentos son respecto al centroide de las áreas que cruzan el nivel: `A` en una barra y espesor por longitud de borde en una lámina. Si ninguna tiene área, como en resortes solos, es la media de sus puntos. El piso y cada grupo tienen el suyo, publicado en `bottom_point` y `top_point`. Para sumar grupos hay que llevar sus momentos a un mismo punto: `M' = M + r × F`.

Con P-Delta los brazos son los de la geometría sin deformar, y el momento del axil por la flecha entra con las acciones de segundo orden de cada extremo.

## 4. Temperatura en una cercha

La temperatura de una cercha entra como fuerzas en los nudos, fuera de `respond`. Sin ellas, la riostra caliente daría una fuerza de piso falsa. `Element::initial_loads` las devuelve y el corte las trata como una carga más de la barra.

## 5. Deriva

`(u_arriba − u_abajo)/h` en cada par de nudos de una misma vertical, según X e Y. Se publica la mayor y la menor con su signo y su nudo. El valor es elástico: no lleva ningún factor de norma.

En los máximos y mínimos de `timeHistory` se superpone la deriva de cada línea y después se busca el extremo. No es la resta de dos desplazamientos máximos de instantes distintos.

## 6. Masa y centros

La masa es la nodal que usó el análisis, por encima del nivel inferior y hasta el superior. Un estático no tiene la que sale de cargas. El centro de masa es su media ponderada.

El centro de rigidez es el punto que no se mueve si un par unitario gira el diafragma del nivel superior. Con el maestro en `p`, traslación `u` y giro `θ`:

`u + θ × r = 0`, luego `x = p_x − u_y/θ` e `y = p_y + u_x/θ`.

Se resuelve un par por piso con una sola factorización. Los demás pisos quedan libres, así que el punto depende del edificio entero y no solo de las columnas del piso. En un piso de voladizos coincide con `Σ k x/Σ k`. Es nulo en 2D y sin exactamente un diafragma libre en el nivel.

## 7. Límites

- `modal` da la masa y los centros, pero no derivas ni fuerzas por piso. El espectro las combina modo a modo: véase `ENG-ANL-012.md`.
- En `nonlinearStatic` y `pushover` las fuerzas salen de las mismas acciones de extremo, con la fuerza interna de la barra en ese estado. Los momentos son respecto a los puntos sin deformar.
- La exportación a tablas de Python no incluye pisos.

## 8. Comprobaciones

- Edificio asimétrico con columnas, vigas, muro y riostra: las seis fuerzas de cada piso, iguales a las cargas de encima llevadas a mano al mismo punto. La suma de los grupos da el total.
- Riostra caliente: fuerza de piso nula, y la riostra empuja con su axil.
- Derivas iguales a las de los desplazamientos de los seis pares de nudos.
- Centros de cuatro voladizos desiguales, a mano. Una fuerza por el centro de rigidez no gira el piso.
- Voladizo con P-Delta: momento `H h + P u`.
- Sismo en el tiempo: el cortante del piso, igual al basal en el instante del pico, y derivas contrastadas con la historia de los nudos.
- Torre de 20 pisos y 3405 nudos: cortante y peso de cada piso iguales al cálculo a mano, con error relativo de 1,7e-10.
