# Bitácora de sala limpia · ENG-GEO-012

- Ticket / PR: MAM-1055, límites de la capacidad portante de zapatas. Sin PR.
- Autor: Amp, subagente · 2026-12-24.
- Rol: implementador.
- Contrato implementado: `HansenGeneral`, `TwoLayers`, `SeismicCoefficients`, `Stiffness`, `Soil::local_shear`, `Reduction` y `Capacity::reduced` en el módulo `bearing` de `engine-geo` (`crates/engine-geo/src/bearing/{hansen_general,layered,seismic,local_shear,reduction}.rs`). Amplía ENG-GEO-008.
- Fuentes permitidas usadas, leídas en su página:
  1. J. Brinch Hansen, *A revised and extended formula for bearing capacity*, Danish Geotechnical Institute Bulletin 28, 1970: https://www.geo.dk/media/1431/geodgibulletinno28.pdf. Ecuaciones 8 a 10, 17 a 25 y 28 a 37, y el texto de §§ 6, 8, 9 y 11.
  2. USACE EM 1110-1-1905, *Bearing Capacity of Soils*, 1992: https://web.archive.org/web/2017id_/http://www.publications.usace.army.mil/Portals/76/Publications/EngineerManuals/EM_1110-1-1905.pdf. §4-2d y g, ecuaciones 4-10a y b, figura 4-2, ecuaciones 5-5c a e.
  3. R. Paolucci y A. Pecker, *Seismic bearing capacity of shallow strip foundations on dry soils*, Soils and Foundations 37(3), 1997, acceso libre: https://www.jstage.jst.go.jp/article/sandf1995/37/3/37_3_95/_pdf. Ecuaciones 7 a 13, figuras 9 a 12 y conclusiones.
  4. R. C. Welch y S. I. Thornton, *Arkansas Bridge Foundations: Design and Analysis* (HRC-39): https://media.ark.org/ardot/HRC39_Arkansas_Bridge_Foundations_Design_and_Analysis.pdf. Ecuaciones 2-13a a g y 2-14, tablas 2-5 a 2-7 y ejemplo 10 (factores de Vesic 1973).
  5. M. Dalili Shoaei y otros, *Review of available approaches for ultimate bearing capacity of two-layered soils*, J. Civil Engineering and Management 18(4), 2012: https://journals.vilniustech.lt/index.php/JCEM/article/download/4471/3808. Tablas 2 y 3 (Hanna).
  6. GeoTerva, página sobre la teoría de Richards, Elms y Budhu: https://geoterva.com/theory/seismic-bearing-capacity-strip-footing. Tabla 1 de factores estáticos y ejemplo del §9. Sus ecuaciones no se ven en el texto leído.
  7. F. Castelli y E. Motta, *Seismic bearing capacity of shallow foundations*, InTech: https://cdn.intechopen.com/pdfs/30125/InTech-Seismic_bearing_capacity_of_shallow_foundations.pdf. Ecuación 14 y conclusiones, solo como contraste.
- Leídas solo en extractos del buscador, sin abrir el documento:
  - B. M. Das, *Shallow Foundations*, https://staff-old.najah.edu/sites/default/files/ (ecuaciones 4.28 a 4.40 y 6.20 a 6.29) y su edición de 1999, https://silo.pub/shallow-foundations-bearing-capacity-and-settlement.html (ec. 4.60); y *Principles of Foundation Engineering*, https://civilittee.com/download/1739922082.pdf (ejemplos 4.4 y 4.5).
  - informe PEER 504, https://peer.berkeley.edu/sites/default/files/peer_504_c._harden_t._hutchinson_g._martin_b._kutter.pdf (ecuaciones 4.51 a 4.61).
  - FHWA NHI-06-089, https://www.fhwa.dot.gov/engineering/geotech/pubs/nhi06089.pdf (ecuaciones 8-11 y 8-12), y FHWA-SA-02-054, https://highways.dot.gov/sites/fhwa.dot.gov/files/FHWA-SA-02-054.pdf (§5.2.3.6).
  - EM 1110-1-1905 de 2025, https://publibrary.sec.usace.army.mil/ (ecuaciones 5-17 y 5-18).
  - Tesis de la American University of Beirut, https://scholarworks.aub.edu.lb/server/api/core/bitstreams/6770c9ac-4e3c-4100-a626-f2c0d6d3dd98/content (tabla 2.9 y la ecuación de capa débil sobre fuerte).
- Conocimiento general, no verificado en su original: no se abrieron los artículos de Meyerhof (1974), Meyerhof y Hanna (1978), Hanna (1982), Richards, Elms y Budhu (1993), Vesic (1973) ni el libro de Terzaghi (1943). Lo que se les atribuye viene de las fuentes citadas.
- Derivaciones propias: las señaladas como tales en este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y contra ejemplos y tablas publicados, en `crates/engine-geo/tests/bearing_more.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

ENG-GEO-008 §5 deja fuera la carga horizontal según `L'` en Hansen, los terrenos de dos capas, el sismo y la rotura local. Aquí se cubren sin cambiar ningún resultado anterior: los cuatro métodos, `Method`, `Case` y `Capacity` quedan como estaban, y en los archivos existentes solo cambian la documentación y las declaraciones de módulos.

## 2. Hansen general

`Hansen` sigue rechazando la carga según `L'`, porque sus pruebas lo exigen. El tipo nuevo `HansenGeneral { full_length }` implementa el mismo rasgo.

Hansen (ecs. 34 a 37) usa dos juegos de factores. El juego B, con `H_B`, comprueba la rotura por los lados largos; el juego L, con `H_L`, por los cortos. En los términos de cohesión y sobrecarga manda el juego que da menos. En el de peso manda B si `B i_γB ≤ L i_γL`, y L si no.

ENG-GEO-008 no usa los factores de forma de Hansen 1970, acoplados con la inclinación, sino los del EM, sin acoplar. Para que la carga según `B'` dé el `Hansen` de hoy, la combinación es esta:

| parte | juego B | juego L |
|---|---|---|
| inclinación | la de hoy con `H_B` | la misma con `H_L` |
| profundidad | `D/B` | `D/L` (ecs. 34-35) |
| forma de c y q | la de hoy, con `B'/L'` | la misma con `ρ = max(B'/L', i_qL L'/B')` |
| forma de γ | `max(0,6; 1 − 0,4 B'/(L' i_γL))` | 0,6 |

- `i_qL L'/B'` es el acoplamiento de Hansen (ec. 23). El mínimo `B'/L'` es una decisión propia: con él, una zapata cuadrada da lo mismo con la carga en cualquiera de sus ejes.
- La forma del peso es la de las ecuaciones 24 y 25 sin el acoplamiento con la inclinación del propio juego. Es la de hoy cuando `H_L = 0`, y vale 0,6 a los dos lados del cambio de juego, así que no salta.
- Con `φ = 0`, la ecuación 21 impresa es `s_cL = 0,2 i_cL L/B`, con `i_c` aditivo, que vale 0 sin carga horizontal. Eso contradice la ecuación 19 (`0,2 B/L` con carga vertical) y el texto del § 8 (al deslizar, la forma pierde su influencia). Se usa `0,2 L/B (1 − 2 i_cL)`, que cumple los dos extremos. Es una lectura propia de la errata.

Diferencia con la fórmula literal de 1970, en un barrido con `c = 0`, φ de 20° a 40°, `L/B` de 1 a 10, `D/B` hasta 1, `H_B/V` hasta 0,3 y `H_L/V` hasta 0,5: el término de peso sale entre 0,63 y 1,00 veces el suyo; el de sobrecarga, entre 1,00 y 1,60. El exceso viene del factor de forma del EM. El `Hansen` de hoy ya lo tiene: hasta 1,43 con `H_B/V` hasta 0,3.

Con carga según `L'`, la base y el terreno deben ser horizontales. La comprobación de deslizamiento usa la resultante.

## 3. Dos capas

`TwoLayers` usa cualquier `Method` para la capacidad de cada suelo. La carga debe ser vertical, y la base y el terreno, horizontales.

**Fuerte sobre débil, punzonamiento.** Un bloque de lados verticales baja a través de la capa de espesor `H`. Equilibrio, con perímetro sobre área `2(1 + B'/L')/B'`:

`q_u = q_b + 2H(1 + B'/L')/B' · [c_a + (σ'_D + ½γ₁H) K_s tanφ₁] − γ₁H ≤ q_t`

Con `σ'_D = γ₁D` son las ecuaciones de Meyerhof y Hanna. La ecuación 4-10a del EM tiene un factor 2 de más para la faja: el equilibrio, la fuente 5 y Das dan 1 para la faja y 2 para la circular. `K_s` y `c_a/c₁` se publican como gráficos, así que los da quien llama. No se digitalizaron los gráficos. La razón `R_bc` de la figura 4-2d del EM está definida como arena entre arcilla, pero su eje va de 0 a 1, así que parece invertida.

**Profundidad a partir de la cual la capa inferior no importa** (`punching_limit`): `q_b` crece linealmente con `H`, luego `q_u = q_t` es una ecuación de segundo grado en `H`. Si ni los lados ni la profundidad aportan resistencia, no hay tal espesor y el resultado es `None`.

**Fuerte sobre débil, área proyectada.** Reparto 2 a 1 hasta `(B' + H)(L' + H)`: `q_u = σ'_D + (q_b − σ'_D − γ₁H)(B' + H)(L' + H)/(B'L') ≤ q_t`. Es equilibrio del incremento de presión, y solo este se reparte. El EM de 2025 multiplica por la razón de áreas toda la `q_b`, sin separar la sobrecarga, y da algo más.

**Débil sobre fuerte.** `q_u = q_t + (q_b − q_t)(1 − H/H_f)²`, y `q_t` desde `H = H_f`. Hay dos versiones publicadas: `(H/D)²` (extractos de una tesis y de ediciones recientes de Das) y `(1 − H/D)²` (fuente 5, tabla 2, y Das 1999). La primera daría la capa débil con `H = 0`, cuando la zapata ya apoya en la fuerte. Solo la segunda cumple los dos extremos. `H_f` lo da quien llama; Meyerhof y Hanna sugieren `B` en arena suelta o arcilla y `2B` en arena densa.

Las dos capas usan la misma `D` en sus factores de profundidad, y por eso dos capas iguales dan el suelo homogéneo. Es seguro con la capa débil debajo. Con la fuerte debajo puede no serlo, porque el suelo de encima es peor (Hansen, § 9): entonces conviene `depth = 0`, que además es la fórmula de Meyerhof y Hanna.

## 4. Sismo

El sismo reduce la capacidad por la inercia de la estructura, que inclina la carga, y por la del suelo. Hay dos caminos, y no se deben mezclar:

1. `soil_inertia`: solo la del suelo. Paolucci y Pecker, ec. 10: `(1 − k_h/tanφ)^0,35` para q y γ. La carga horizontal sísmica va en `Load`, y la inclinación la ponen los factores del método. Sustituye al factor `(1 − k_h/0,85)³` de su ecuación 13, que no se usa.
2. `soil_and_load_inertia`: las dos a la vez, con las cuñas de Coulomb de Richards, Elms y Budhu y `δ = φ/2`. `N_qE = K_PE/K_AE` y `N_γE = tanα_AE (K_PE/K_AE − 1)`; se devuelven los cocientes con sus valores estáticos. Para la cohesión, `(N_qE − 1)/(N_q − 1)`, que los autores dan como aproximación. Multiplica una capacidad calculada sin carga horizontal.

`Reduction::includes_load_inclination` distingue los dos, y `Capacity::reduced` rechaza el segundo si la capacidad ya tiene factores de inclinación.

`k_v` es positivo cuando aligera el suelo. En las dos teorías los pesos escalan con `1 − k_v` y la inclinación es `k_h/(1 − k_v)`. Por eso los factores de q y γ llevan `1 − k_v`, y la capacidad se compara con la carga vertical durante el sismo. En el primer camino es una extensión propia, por homogeneidad: el artículo no trae `k_v`. En el segundo, las fuentes dan `q_uE` sin ese factor, es decir, frente a la carga estática; sin cohesión, las dos formas son equivalentes.

Paolucci y Pecker dan el efecto en la cohesión solo como gráfico (de 1 a cerca de 0,86 con `k_h = 0,5`). No se programa: `soil_inertia` rechaza suelos con cohesión. Con `φ = 0` no hay factores; el artículo dice que la inercia del suelo es despreciable hasta `k_h ≈ 0,2`.

Otra versión de `N_γE`, `2(N_qE + 1) tanφ` (PEER), no sale del equilibrio de las cuñas y no se usa.

## 5. Rotura local

`Stiffness::rigidity` da `I_r = G/(c + σ' tanφ)`, con `σ'` a `B'/2` bajo la base; `I_rr = I_r/(1 + ε_v I_r)`; el índice crítico `½ e^{(3,30 − 0,45B'/L') cot(45° − φ/2)}` y los factores de compresibilidad (fuente 4; `I_rr` y `ε_v`, fuente 2). Las constantes son coherentes: como `sinφ cot(45° − φ/2)/(1 + sinφ) = tanφ`, en el índice crítico el exponente es `tanφ [−4,4 + 0,6r + 3,07 log₁₀e (3,30 − 0,45r)]`, que se anula salvo 1,4e-4. Con `φ = 0` y zapata cuadrada, los dos ajustes publicados se cruzan en 1,002; ahí el factor se limita a 1, como dice la fuente.

`ζ_cc = ζ_qc − (1 − ζ_qc)/(N_c tanφ)`, y `N_c tanφ = N_q − 1`. En extractos de otros libros aparece `N_q tanφ`; no cumple los estados correspondientes y no se usa.

`Soil::local_shear` aplica dos tercios a `c` y a `tanφ` (Terzaghi; los documentos de la FHWA escriben 0,67). La adherencia de la base también se reduce, por decisión propia, para que no supere a la cohesión. No se debe usar a la vez que el índice de rigidez.

`Capacity::reduced` multiplica cada término por sus factores. Un término negativo, como el peso en una ladera sin drenaje, es una acción, y ningún factor menor que 1 lo reduce.

## 6. Comprobaciones

28 pruebas en `crates/engine-geo/tests/bearing_more.rs`, por la API pública. Las 22 de ENG-GEO-008 pasan sin cambios.

- Hansen general: igualdad exacta con `Hansen` sin carga según `L'`, también con base inclinada, pendiente y `φ = 0`; simetría de la cuadrada al girar los ejes; cada juego a mano; 400 pasos de carga sin saltos ni subidas.
- Capas, ejemplos de Das: 282,6 kPa (arena sobre arcilla; `q_t` = 3262,7) y 656,4 kPa (arcilla sobre arcilla; `q_t` = 715,8). La diferencia se debe al redondeo de `π + 2` a 5,14.
- Punzonamiento contra el equilibrio del bloque, con el cortante de los lados integrado en la prueba; espesor límite por los dos lados; capas iguales con los cuatro métodos; `H = 0`; área proyectada y capa débil a mano.
- Sismo: coeficientes nulos dan exactamente 1. Las cuñas coinciden con una búsqueda numérica del plano de rotura (1e-9, y 1e-6 en `N_γ`). Ejemplo de la fuente 6: 874,14 y 335,28 kPa. `k_v` con los dos signos, monotonía y rechazo de la doble cuenta.
- Rotura local: ejemplo 10 de la fuente 4 (`I_r` = 105, crítico 212, factor 0,71), 12 valores de la tabla 2-5, 8 de la 2-6 y 4 de la 2-7; índice infinito y los dos lados del crítico.
- Cada error.

## 7. Límites y dudas

- Hansen general: sin base inclinada ni pendiente cuando hay carga según `L'`. Si las dimensiones efectivas y las totales guardan proporciones distintas, puede haber un salto al aparecer `H_L`, porque `D/L` es menor que `D/B` y la forma no lo compensa.
- Dos capas: solo dos, carga vertical y terreno horizontal; un solo `γ₁` medio. No se combinan con el sismo. La capa inferior se supone indefinida.
- Área proyectada: no calcula el espesor desde el que manda la capa superior.
- Los factores sísmicos son de faja. Fuente 7: multiplicar los efectos del suelo y de la carga puede ser inseguro con coeficientes altos.
- Un gráfico de Das, atribuido a Richards y otros, da 0,38 (q), 0,44 (c) y 0,13 (γ) para φ = 25° y `k_h = 0,25`; las expresiones cerradas dan 0,466, 0,405 y 0,216, y reproducen el ejemplo de la fuente 6. No se pudo ver el artículo original para saber por qué difieren.
- Sin cobertura: sismo con `φ = 0`, cohesión en `soil_inertia`, zapatas circulares, licuación y presiones de poros.
