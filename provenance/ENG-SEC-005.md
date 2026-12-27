# Bitácora de sala limpia · ENG-SEC-005

- Ticket / PR: MAM-1055, vigas y columnas de hormigón con las fuerzas del análisis. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `concrete_design` de `engine-input/1` y `concrete_members` de `results/1`. Amplía `engine-design` (`shear`, `section::cracks`), que sigue sin conocer el análisis.
- Fuentes permitidas usadas: `ENG-SEC-004.md` y `ENG-ANL-012.md`. No se abrió ninguna norma.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/`, `crates/engine-api/tests/concrete_members.rs` y `bindings/python/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Reparto de responsabilidades

`engine-design` dice cuánto resiste una sección. `engine-api/src/concrete_members.rs` dice qué barras llevan cada sección y qué casos las cargan, y `run/concrete_members.rs` las compara con el documento de resultados ya terminado. Un método de análisis nuevo que escriba `stations` sirve sin cambios. Los coeficientes vienen de la entrada.

## 2. Ángulo de las bielas

Con cotangente `c`, los estribos dan `V_c + (A f / s) z c` y las bielas `σ b z c / (1 + c²)`. El primero crece siempre; el segundo crece hasta `c = 1` y después baja. La resistencia, el menor de los dos, es máxima donde se cruzan con `c ≥ 1`. Sin aporte del hormigón, `1 + c² = σ b s / (A f)`. Se busca por bisección entre los límites de quien llama y, si no hay cruce, se toma el límite que más resiste.

El ángulo es el de mayor resistencia a cortante. No busca el que menos estribos pide para una fuerza dada, ni tiene en cuenta la torsión.

## 3. Cortante en dos direcciones

Los estribos y las bielas de cada dirección tienen su parte usada, `a` y `b`. Se unen como `(aⁿ + bⁿ)^(1/n)`. El exponente lo da quien llama. En una sección circular con las dos direcciones iguales, `n = 2` es exacto: el resultado no depende de los ejes.

El aporte del hormigón se agota en la misma superficie. Con `e = ((V_y/V_cy)ⁿ + (V_z/V_cz)ⁿ)^(1/n)`, si `e > 1` el hormigón toma `V_y/e` y `V_z/e`, y los estribos el resto. Con una sola dirección es `V − V_c`. Si una dirección con cortante tiene `V_c = 0`, el hormigón no aporta en ninguna.

La torsión suma en la rama y la pared más desfavorables. La tracción longitudinal es la suma de las dos celosías y la torsión.

## 4. Separación de fisuras

En una fisura, el hormigón de la franja traccionada no tiene tensión. La adherencia `τ` en el perímetro de las barras se la devuelve en una longitud `l`: `τ Σ(π φ) l = f_ct A_c`. Con `φ = 4 A_s / Σ(π φ)` y `ρ = A_s / A_c`, `l = (f_ct / 4τ) φ/ρ`. La separación queda entre `l` y `2l`, y crece con el recubrimiento. Por eso `s = k_c · recubrimiento + k_b · φ/ρ`, con los dos factores de entrada.

Una fisura recién abierta deja en las barras `σ = f_ct (1 + n ρ)/ρ`. El hormigón entre fisuras quita `β σ / E_s` a la deformación media, con `β` de entrada, y deja al menos una parte `least_strain` de la deformación de la barra.

La franja sigue la dirección de la cara más traccionada y no pasa del eje neutro. Descuenta huecos. Sin curvatura es toda la sección, lo que da la mayor separación. El recubrimiento es la distancia libre al contorno, la mayor de las barras de la franja.

## 5. Unión con el análisis

Para cada barra y cada nombre pedido se recorren todas las estaciones, que incluyen los extremos de cada diagrama. `N`, `My` y `Mz` tienen los mismos ejes y signos en los dos lados.

- En un espectro, la flexión usa las tres filas de `concurrent`, que sí actúan juntas. El cortante y la torsión usan sus máximos por separado, que es más desfavorable.
- `maximum` y `minimum` de `timeHistory` se rechazan: no actúan juntos.
- Un nombre que está a la vez en un caso y una combinación se rechaza.
- Si la barra es más rígida en un eje local y el contorno en el otro, con más de un 10 % de diferencia en los dos, una de las secciones está girada 90° y se rechaza.
- `shear_tension` suma la tracción de la celosía como axil. Junto a un momento máximo es más desfavorable que la realidad.

## 6. Barras cortadas y valores en cada punto

Una barra no toma su fuerza junto a su extremo. La adherencia se la da en la longitud de anclaje `l`, que entra como dato. Con adherencia uniforme la fuerza posible crece en línea recta, así que cada grupo trabaja en `x` con la parte `mín(1, (x − a)/l_a, (b − x)/l_b)` de su área, entre sus extremos `a` y `b`. Con `l = 0` la barra está sujeta en el extremo. Si dos tramos del mismo grupo se solapan, cuenta el que más trabaja, no la suma.

La resistencia cambia de pendiente donde la barra empieza, donde acaba y donde queda anclada, y ahí puede estar el peor punto. Esos lugares se añaden a las estaciones; donde la barra empieza o acaba, a los dos lados. Entre dos estaciones las fuerzas de un caso salen del equilibrio. En un espectro no actúan juntas: el punto toma las filas de las dos estaciones vecinas. Cada modo varía en línea recta entre ellas, y la combinación cuadrática de rectas es convexa, así que esas filas encierran la suya.

En cada punto se dan además:

- El momento resistido con el axil fijo, según y y según z y en los dos sentidos. Es el corte de la superficie de interacción de `ENG-SEC-002.md` a axil constante. Con varias filas se toma el menor.
- La misma comparación en la dirección del momento pedido. Pasa de 1 a la vez que la de las tres fuerzas juntas, porque las dos dicen si el punto está dentro de la superficie, que es convexa sin factores.
- El área mínima de cada grupo con los demás fijos. La sección se construye de nuevo con cada área, y la raíz se busca entre un área que no resiste y otra que sí, por secante con bisección cada tres pasos, hasta una parte en 10⁶. Se devuelve el lado que resiste. Sin solución con menos área que la sección bruta es `null`.
- La tensión de las barras con las fuerzas mayoradas, en el estado de equilibrio con las curvas de resistencia. Un bloque rectangular no define tensiones intermedias y se rechaza.

**Puntos elegidos (MAM-1055).** `stations.count` añade `n` puntos iguales, `k/(n−1)`, a los de la barra. No se interpolan: el análisis lee sus fuerzas ahí, por el mismo camino que `load_envelopes.stations`, así que valen con cargas que varían y con espectro. Las barras nombradas llevan esos puntos también en los resultados de cada caso. Entre dos de ellos queda, como mucho, `w s²/8` del momento, con `s` su separación; los máximos de los diagramas ya eran puntos. Comprobación: carga triangular contra sus integrales a 1e-9, y con espectro contra el mismo pilar partido por un nudo en ese punto, a 1e-9.

**En una sección suelta (MAM-1055).** `bars[].anchorage` de una sección da la longitud que hay detrás de ella y la que pide la fuerza entera. Usa la misma función que las barras cortadas (`concrete_sections::anchored`), que también usan los tirantes de encepados: `min(disponible/necesaria, 1)` del área. Vale para `strength`, `service` y `hinge`, en `concreteSections` y en las secciones de zapatas y muros. Sin adherencia más detallada, la longitud necesaria la calcula quien llama. Los tendones y las secciones por fases quedan fuera, y en una pieza lo dice `bars` de la pieza. El diámetro que `bond` deduce de las barras sale del área que trabaja, igual que en las cortadas. Comprobación: momento con bloque rectangular a mano a 1e-9, con partes 0, 1/4, 1/2 y 1, y los mismos números que una sección con esa área.

## 7. Comprobaciones

- Barras cortadas: viga apoyada con dos grupos. El momento resistido a cada lado del corte, dentro del anclaje y fuera de él es el del bloque rectangular a mano. El área pedida es la raíz de la ecuación de segundo grado.
- Espectro: el punto añadido encierra el valor de un nudo puesto ahí, y no pasa de 1,4 veces ese valor.


- Ángulo: el cruce a mano, los límites, y 2 101 cotangentes que nunca resisten más, con y sin hormigón.
- Dos direcciones: igual a una sola cuando la otra es cero; sección circular girada; suma con exponente 1.
- Fisuras: franja de una viga con dos diámetros a mano, una sección en U con dos ramas, y un cajón traccionado.
- Viga apoyada con carga uniforme: `q L²/8` en el centro y `q L/2` en los apoyos, y las mismas relaciones que `concreteSections`. Repetida en kN y m.
- Columna con empuje en las dos direcciones, axil y torsión.
- Espectro con gravedad: la peor de las filas simultáneas, que difiere de usar los máximos.

## 8. Límites

- No dice si una barra cumple. La elección de barras y estribos, la esbeltez y las flechas están en `ENG-SEC-006.md`.
- El brazo `z` y el aporte del hormigón son constantes: no cambian con el axil de cada estación.
- El cortante cerca del apoyo se compara entero; `range` permite empezar más adentro.
- No comprueba anclajes, separación de barras, armadura mínima ni nudos.
- Tiempo: unos 16 µs por punto comprobado, en un núcleo. Un edificio de 790 barras con 8 combinaciones, 40 560 puntos, pasa de 1,1 a 1,8 s.
