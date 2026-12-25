# Bitácora de sala limpia · ENG-MPO-001

- Ticket / PR: MAM-1055, casas y edificios de mampostería. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulo `masonry` de `engine-design`, y método `masonry` de `engine-input/1` y `results/1` (sección 12).
- Fuentes permitidas usadas: las de la tabla. Son informes, guías y artículos públicos.
- Derivaciones propias: las de las secciones 2 a 9.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, con ejemplos publicados y con ensayos, en `crates/engine-design/tests/masonry.rs` y `crates/engine-api/tests/masonry.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| Celano, Argiento, Ceroni y Casapulla (2021), *Materials* 14(11) 3063, <https://doi.org/10.3390/ma14113063> | Turnšek y Čačovič (ec. 13) con el factor de forma, longitud comprimida de Magenes y Calvi (ec. 10), junta escalonada de Mann y Müller, talón (ec. 2), y las tablas 5 y 6 con 53 ensayos. |
| FEMA 356 (2000), cap. 7, <https://www.nehrp.gov/pdf/fema356.pdf> | Rigidez de muros (C7-1 y C7-2), modos (7-3 a 7-6), diagonal de Mainstone (7-14) y apoyo excéntrico en columna y viga (7-16 a 7-19). |
| NZSEE, *Seismic Assessment of Existing Buildings*, C8 (2017), <https://www.building.govt.nz/assets/Uploads/building-code-compliance/b-stability/b1-structure/seismic-assessment/c8-unreinforced-masonry-buildings.pdf>, secciones C8.8.5 y C8.8.6 | Balanceo con peso propio (C8.32) y tabla C8.12 de muros que se doblan entre pisos. |
| Moretti (2015), <https://w.thescipub.com/pdf/ajeassp.2015.748.766.pdf>, extractos | λ y longitudes de contacto de Stafford Smith y Carter (ecs. 6, 7, 14 y 15), ancho desde ellas (ec. 13, y la mitad de ese como ancho eficaz) y un tercio de Holmes (ec. 5). |
| Martens y Vermeltfoort (2017), <https://pure.tue.nl/ws/portalfiles/portal/93337487/ARCHING_EFFECT_IN_LATERALLY_LOADED_URM_WALLS_3_mei.pdf> | Contacto con centroide, factores 1,5 y 2 de `f (t/L)²`, salto hacia el otro lado y dos ensayos. |
| Vinci (2014), <http://www.edificiinmuratura.it/userfiles/Articoli/4_Analisi_Meccanismi_Locali.pdf> | Trabajo virtual, masa que participa (ecs. 3 a 5) y ejemplo 1. |
| Regione Marche, *Repertorio dei meccanismi di danno*, <https://docenti.ing.unipi.it/~a005843/Costruzioni%20in%20zona%20sismica/12-3G-ANALISI-MECCANISMI-LOCALI.pdf>, §§ 2.1.1, 2.3.1, 3.1.1, 3.1.2, 3.3.1 y 3.3.2 | Vuelco y flexión vertical, con sus ejemplos. |
| Yaw (2022), <https://gab.wallawalla.edu/~louie.yaw/structuralanalysis/RigidDiaphragms.pdf> | Ejemplo completo de diafragma rígido. |
| Anderson y Brzev (2009), cap. 4, <https://www.ccmpa.ca/wp-content/uploads/2012/02/Chapter4SeismicDesignGuide.pdf>, extractos del ejemplo 3 | Método de quitar la franja de huecos, con las tablas 2 y 3. |
| UFC 3-340-02, <https://www.wbdg.org/FFC/DOD/UFC/ARCHIVES/ufc_3_340_02.pdf>, solo un extracto de un buscador | Patrones habituales de paneles con dos, tres y cuatro lados. No su reducción de momentos en las esquinas. |

No se leyeron en su fuente original Turnšek y Čačovič, Mainstone, Stafford Smith, Holmes, Mann y Müller, McDowell ni Johansen. La fórmula cerrada de Johansen con lados desiguales, el criterio de Coulomb y los momentos de barra empotrada son conocimiento general; se comprobaron como dice la sección 10. FEMA 306 solo se obtuvo en sus primeras páginas y no se usó.

## 1. Problema

Se necesitan la resistencia y la rigidez de muros de mampostería sin armar, armados y confinados, el reparto del cortante entre los de una vivienda, los rellenos de pórticos y los muros fuera de su plano, sin nombrar ninguna norma ni llevar sus factores.

## 2. Flexión y axil

`section` ya admite varios materiales, así que un muro armado o confinado se arma con él: la documentación del módulo lo enseña. `SectionStrength` exige una barra y algo de tracción. `bending::unreinforced` pone en un punto interior una barra con la milmillonésima parte de la resistencia, y así sirve la misma búsqueda para cualquier contorno.

Con altura, `slender` integra `e″ = −κ(e) − p/N` entre los extremos, con material sin tracción: `κ/N = 12e/(E t³)` hasta `t/6`, y `2/(9E u²)` después, con `u = t/2 − e`. Se busca la pendiente inicial; el signo de `∂e/∂pendiente` dice si la forma es estable. La resistencia es la mayor carga con solución estable y sin pasar la tensión dada.

## 3. Cortante en el plano

- Deslizamiento: `V = c t L′ + μN`, `L′ = 3(L/2 − V h₀/N) ≤ L`. Es lineal en V; si `V h₀/N ≥ L/2`, solo queda `μN`. Se mira en la base y en la cabeza.
- Tracción diagonal: `V = L t f/b · √(1 + σ/f)`, con σ a media altura.
- Talón y balanceo: momento `N/2·(L − N/(s t))` y `N L/2`; con dos extremos fijos `V = (Mbase + Mcabeza)/h`, y si no `M/h₀`.
- Con castillos y barras, sus términos los da quien llama.

## 4. Rigidez

`1/K = h³/(αEI) + h/(G A)`, con α de 3 o 12. Para huecos hay dos métodos: quitar la franja y poner sus machones, y resolver machones unidos por dinteles. En el segundo, tomar rígido el muro de encima y de debajo de las ventanas daba más rigidez que el muro sin huecos. Ahora esas partes también se deforman, con la longitud del machón más la mitad de los huecos vecinos.

## 5. Reparto

Rígido: `K = Σ k d dᵀ`, centro donde el giro no da fuerza, y torsión respecto a él; muros en cualquier ángulo. Flexible: vigas simples entre líneas, con voladizos colgados del último vano; la reacción de cada línea baja al piso inferior en su sitio.

## 6. Rellenos

Mainstone y longitudes de contacto. Modos: compresión de la diagonal; esquina, por equilibrio con tensión uniforme en el contacto; deslizamiento, `R (cos θ − μ sen θ) = cA + μW`; y grieta central, `τ² = f(f + σ)` con τ y σ medias, que es una cuadrática en R. La carga sobre la columna reparte entre dos distancias; dos puntos de Gauss son exactos porque los esfuerzos son cúbicos.

## 7. Arco

Dos mitades rígidas entre contactos: `r² = r₀² − (L/2)·(σL/E + holgura + H/k)` y `q = 8Hr/L²`. Para una profundidad dada, el máximo de `σ√(a − bσ)` está en `2a/(3b)`: antes de aplastarse, el muro salta. Sin profundidad dada se busca la mejor, que es una cota superior.

## 8. Líneas de rotura

La flecha es `mín θᵢ dᵢ` sobre los lados con apoyo. Con eso salen todos los patrones de 1 a 4 lados sin elegirlos, y el área de cada pieza se integra exacta. Quedan de 0 a 3 giros libres: rejilla y descenso.

## 9. Mecanismos

Trabajo virtual con los desplazamientos exactos en la posición girada, no solo los iniciales. En flexión vertical la cabeza sigue su vertical, y el bloque superior gira lo que haga falta. `Facade::weakest` busca la altura de rotura entre cada dos saltos de carga o espesor; donde cambia el espesor, la rótula va en la parte delgada.

## 10. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Sección sin armar, rectángulo en los dos planos y T | Bloque a mano | menos de 1e-6 |
| Muro esbelto | Euler; secante; primera integral, agrietado | 1 % con excentricidad pequeña; 1e-8; 1e-6 |
| Modos en el plano | Equilibrio y tensión principal | 1e-12 |
| 53 ensayos con extremos fijos | Cortante medido | media 0,94, variación 0,23 |
| Talón de esos 53 | Tabla 6 de Celano et al. | menos de 0,5 % |
| Franja de huecos | Guía canadiense, 1,709 y 1,070 | 0,1 % y 0,2 % |
| Machones con dinteles, seis muros | Tensión plana, malla propia de 5 cm | de −9 % a +4 % |
| Diafragma rígido | Yaw, todas sus fuerzas en x | 0,002 kip |
| Dos pisos con muros oblicuos | Equilibrio y compatibilidad | 1e-9 |
| Diafragma flexible, dos pisos con líneas distintas | A mano | 1e-12 |
| Diagonal | Pórtico articulado a mano, ecs. de FEMA 356 | 1e-12 |
| Columna empujada | Área y momento de la curvatura nulos | 1e-7 |
| Arco | Factores 2 y 1,5; dos puntales con geometría exacta | 1e-6; menos de 1 % |
| Paneles de 4 lados, ortótropos y desiguales | Johansen y equilibrio de cada pieza | 1e-9 |
| Paneles de 1, 2 y 3 lados | Cada patrón barrido aparte | 1e-7 |
| Vuelco | Vinci: 0,130 y tirante; Marche: 0,209 y 0,078 | 0,5 % |
| Flexión vertical | Marche: 0,423 a 2,46 m; 0,233 en el piso | 0,2 % |
| Muros uniformes | Tabla C8.12, cuatro apoyos: inicio y caída | 1e-9 y 0,2 % |
| Curva de dos bloques | Posiciones por intersección de círculos | 1e-8 |

En la exploración, que no se guardó, se compararon 400 paneles de cuatro lados y 400 de tres al azar, 200 fachadas y 300 arcos contra barridos densos, y 100 muros esbeltos por encima y por debajo de su límite. Ahí salió un error de signo en la búsqueda de `slender` con presión, ya corregido.

En los ensayos, el modo que gobierna coincide con el visto en 26 de 53: la junta escalonada suele salir por debajo de la grieta diagonal. Los dos ensayos de muros bajos que deslizaron por la base dan 0,55 y 0,63. En la tabla 6, varios valores de su ecuación 10 no salen de los datos de la tabla 5; solo se comparó el talón.

El arco de Eindhoven resistió 10,4 y 12,7 kPa. Con la mejor profundidad de contacto salen 13,8, y con un décimo del espesor y sin subir la tensión, 7,8: los dos ensayos quedan entre ambos.

## 11. Límites

- Los modos en el plano son de muro rectangular con carga centrada en su longitud. Con alas, el momento sale de `section`; el efecto de las alas en la grieta diagonal no se incluye.
- La sujeción que dan las barras verticales a la junta no se cuenta. Es seguro.
- La rigidez es sin agrietar, de un piso con base fija. Una fachada de varios pisos con huecos es un marco: lo resuelve el análisis.
- Rígido y flexible son los extremos; el piso intermedio necesita su rigidez y un modelo de placa.
- La diagonal es de panel lleno. Para huecos no se encontró una reducción con mecánica verificable: son ajustes empíricos y se dejan a quien llama.
- El arco es de una dirección. Sumar el de la otra no tiene aquí solución verificada.
- Las líneas de rotura no incluyen palancas de esquina ni huecos, y suponen que el momento se mantiene al girar. En mampostería sin armar eso no es cierto para la adherencia.
- Los mecanismos son de bloques rígidos, sin deslizamiento ni separación de hojas, y sin la respuesta en el tiempo. Un tirante es una fuerza constante.

## 12. Conexión: método `masonry`

Sin estructura, `Experimental`, por JSON, TOML, Rust y Python. Los datos y sus comprobaciones están en `engine-api/src/masonry/`, y los resultados en `engine-api/src/run/masonry/`. La API solo traduce: lo que faltaba de cálculo se añadió al núcleo.

- `building`: el edificio entero. Une rigidez, reparto, gravedad y modos. La gravedad y el momento bajan por los muros que continúan; un muro al que nadie sostiene es un error, para no perder su carga. Un muro que va al revés que el de encima cambia el signo del momento.
- `stiffness::Joined::tipped`: machones con el momento que llega del piso de arriba. Entra como tensiones lineales a lo largo del muro, `q = 12 M (x − L/2)/L³`; cada machón toma la fuerza y el momento de su parte, hasta la mitad de los huecos vecinos.
- `Perforated::carried`: parte de la carga de arriba y área de muro que baja por cada machón.
- `Pier`: la distancia al momento nulo puede ser negativa o mayor que la altura, y la compresión, una tracción. Con tracción solo queda lo que la tensión principal deja a la grieta diagonal.
- `Pier::strengths`: modos con su factor. Con una sección, su flexión con el axil de cada extremo sustituye al talón y al balanceo, hacia el lado donde es menor.
- `Facade::overturning_at`: vuelco de lo que hay sobre una altura.

La carga lateral se toma en los dos sentidos en cada machón, porque la que levanta un extremo comprime el otro. La torsión que se opone al cortante directo no lo reduce, salvo que se pida. Con diafragma flexible, la carga se reparte en línea sobre la planta, con su resultante en el lugar dado, que debe estar en el tercio central.

Sin factor no hay valor por defecto: cada modo pide el suyo. El factor de forma es 1,5 si no se da, el valor seguro. La profundidad de contacto de un arco se pide, porque la mejor queda por encima de los ensayos.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Momento de arriba en un muro con dos huecos | Equilibrio en la base y de cada machón | 1e-9 |
| Dos pisos, rígido y flexible, con puerta y muro al revés | Cortante, momento y peso en la base | 1e-9 |
| Casa de un piso, rígida y flexible | Centro, torsión, cortantes y cuatro modos a mano | 1e-8 |
| Flexión de un muro confinado del edificio | `concreteSections` con la misma sección | 1e-6 |
| Muro suelto, relleno, arco, panel y fachada | A mano | 1e-6 o menos |

Límites de la conexión:

- La gravedad sola y la flexión fuera del plano no se comparan en `buildings`; se piden en `slender_walls`, `arches` o `panels`.
- El peso va centrado en cada muro: una excentricidad entre el muro de arriba y el de abajo no da momento.
- Entre machones de un muro el reparto es elástico, sin redistribuir cuando uno falla.
- La banda de muro bajo las ventanas no se compara; los machones, sí.
- El piso semirrígido se acota con los dos extremos: son dos edificios en la misma petición.
- `replace_bands` y la rigidez con el extremo superior fijo quedan solo en Rust.
