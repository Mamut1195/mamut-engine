# Bitácora de sala limpia · ENG-GEO-018

- Ticket / PR: MAM-1055, geotecnia sin elementos finitos: taludes, licuefacción, pantallas y respuesta del terreno. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulos `slope`, `liquefaction`, `sheet_wall` y `site_response` de `engine-geo`, y los métodos `slopes`, `liquefaction`, `sheetWalls` y `siteResponse` de `engine-api`.
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: soluciones exactas, sumas y búsquedas independientes, y cálculos a mano publicados, en `crates/engine-geo/tests/`, un archivo por módulo, y `crates/engine-api/tests/geotechnics.rs` para la conexión.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| USACE EM 1110-2-1902 (2003), copia en <http://www.pdhonline.com/courses/c254/c254content.pdf>: apéndices C y F | Talud infinito (ecs. C-22 a C-30), profundidad de la grieta (ec. C-36), por qué hay que quitar la tracción, y los ejemplos F-10/F-11 y F-15/F-17. |
| Fredlund y Krahn, *Comparison of slope stability methods of analysis*, Can. Geotech. J. 14 (1977), <https://www.u-cursos.cl/ingenieria/2008/1/CI52T/1/material_docente/bajar?bajar=1&id=174084> | Cómo cada método es un caso del equilibrio de fuerzas o de momentos con `X = λ·f·E`, y los casos 1 y 3 de su tabla 2. El centro y el radio del círculo se leen de su figura 8 a través de <https://www.naro.go.jp/publicity_report/publication/archive/files/naro-se/nkou43-1.pdf>, que la reproduce. |
| Encuesta ACADS (Giam y Donald, 1989), problema 1(a), leída en <https://opengeorock.org/docs/verification/slope-benchmarks.html> | Geometría, suelo y factor de los árbitros, 1,00. El informe original no se pudo leer. Los resultados de programas de esa página no se usan. |
| Youd et al., *Liquefaction Resistance of Soils*, J. Geotech. Geoenviron. Eng. 127(10), 2001, <http://www.ce.memphis.edu/7137/PDFs/Liquefaction/Youd_et_al___liquefaction_consensus_paper.pdf> | `rd`, curvas de SPT y CPT, finos, índice de suelo, y factores de magnitud y sobrecarga. |
| Andrus, Stokoe, Chung y Juang, NIST GCR 03-854 (2003), <https://nehrpsearch.nist.gov/static/files/NIST/PB2003105809.pdf> | Curva de velocidad de onda y la tabla E.2, Treasure Island. |
| Boulanger e Idriss, UCD/CGM-14/01 (2014), <https://faculty.engineering.ucdavis.edu/boulanger/wp-content/uploads/sites/71/2014/09/Boulanger_Idriss_CPT_and_SPT_Liq_triggering_CGM-14-01_20141.pdf> | Todas las ecuaciones de `boulanger_idriss_*` y tres casos de la tabla 3.1. |
| National Academies, informe 23474, capítulo 7 | Índice de Iwasaki. |
| Yi, *Procedure to evaluate liquefaction-induced settlement based on shear wave velocity* (2010), <https://www.caee.ca/10CCEEpdf/2010EQConf-000291.pdf> | Deformación posterior con la velocidad de onda, y las ecuaciones de Yoshimine. |
| USACE EM 1110-2-2504 (1994), <https://www.publications.usace.army.mil/Portals/76/Publications/EngineerManuals/EM_1110-2-2504.pdf>, capítulo 5 | Presión neta de la pantalla en voladizo completa y método del apoyo libre. |
| Caltrans, *Trenching and Shoring Manual* (2025), <https://dot.ca.gov/-/media/dot-media/programs/engineering/documents/structureconstruction/ts/sc-ts-a11y.pdf>, capítulos 7, 8 y 10 | Método simplificado, levantamiento del fondo según Terzaghi y según Bjerrum y Eide, y los cálculos a mano de los ejemplos 7-1A, 8-1 y 10-2. Sus figuras hechas con programa no se usan. |
| Kottke y Rathje, *Technical Manual for Strata*, PEER 2008/10, <https://peer.berkeley.edu/sites/default/files/web_peer810_albert_r._kottke_ellen_m._rathje.pdf>, apartado 2.1 | Recursión de las ondas, movimiento aflorante e interior, y pasos del método lineal equivalente. Solo la teoría: ni el programa ni sus resultados. |
| Bardet, Ichii y Lin, manual de EERA (2000), <https://www.ce.memphis.edu/7137/PDFs/EERA2/EERAManual.pdf>, apartados 2 y 3 | Módulo complejo y amortiguamiento equivalente. Solo la teoría. |

Idriss y Boulanger, *Soil Liquefaction during Earthquakes* (MNO-12, 2008), de donde salen las deformaciones posteriores con SPT y CPT, solo se leyó en extractos: su PDF no se pudo descargar. Las de SPT coinciden con las de Yi por su relación entre golpes y velocidad.

El apoyo fijo de Blum, el factor de Skempton, el 5,7 y el prisma de Terzaghi, y los muelles con reposo, activo y pasivo son conocimiento general, sin leer en su fuente. Skempton da 7,47 donde la gráfica de Bjerrum y Eide que reproduce Caltrans da 7,6.

La corrección `f₀` de Janbu, el límite `mα < 0,2` de Whitman y Bailey y el bloque de Newmark son conocimiento general, sin leer en su fuente. `f₀` se contrastó con los valores corregidos de Fredlund y Krahn.

## 1. Taludes (`slope`)

### Terreno y rebanadas

El terreno son polígonos cerrados. Se corta en columnas verticales por todos sus vértices; dentro de cada una las aristas son rectas que no se cruzan, y ahí se comprueba que no haya huecos ni solapes. Las rebanadas se cortan donde la superficie de rotura cruza una capa o el nivel de agua, y donde cambia una carga. El peso, su momento, la inercia, la cohesión y la presión de poros se integran con cinco puntos de Gauss, en el ángulo si es un arco: con φ = 0 el círculo es exacto con cualquier número de rebanadas.

El agua por encima del terreno empuja sobre su superficie, también en paramentos verticales; el suelo pesa siempre su peso total. El sismo multiplica el peso del suelo con su agua, en el centro de cada peso. Un anclaje tira de la rebanada en cuya base cruza la superficie, limitado por el bulbo que queda detrás; activo entra entero y pasivo dividido por F. La cabeza de un clavo, en [ENG-GEO-023](ENG-GEO-023.md). La grieta corta la superficie donde el terreno tiene esa profundidad, y su agua empuja la última rebanada.

### Métodos

Con `q = 1/F`, `mα = cos α + sen α·tan φ·q`, `C = (c − u·tan φ)·l·q` y V, H las cargas vertical y hacia el pie:

```text
Fellenius:            N = V cos α − H sen α;                 momentos respecto al eje
Bishop y Janbu:       N = (V − C sen α)/mα;                  momentos, o fuerzas horizontales
Morgenstern-Price:    N = (V + X − X' − C sen α)/mα,  X = λ·f·E
                      E' = [E + H − C cos α + p·(V + X − C sen α)]/(1 + p·λ·f'),  p = (sen α − tan φ·q·cos α)/mα
                      momento de E' respecto al centro de cada base; en el pie E' = 0 y momento = 0
```

Para cada λ se busca `q` con la fuerza sobrante nula, y λ con el momento sobrante nulo. La fuerza sobrante es negativa en `q = 0` si las cargas empujan hacia abajo, y tiende a infinito en el primer polo de `mα`; se busca la primera raíz desde cero, que es el mayor F, dentro de un intervalo que nunca se pierde. λ se tantea desde cero hacia los dos lados hasta 2 y se toma el cambio de signo más cercano a cero.

Avisos: tracción efectiva en la base, `mα < 0,2`, tracción entre rebanadas, y línea de empuje fuera de la masa donde la fuerza pasa del 0,1 % de la mayor.

### Búsquedas

Un círculo queda dado por sus dos extremos en el terreno y su abertura respecto a la cuerda, entre cero y la que lo pone vertical arriba: así todos los puntos de la malla son círculos con sentido. De la malla se refinan sus seis mínimos locales más bajos con búsqueda por patrones de Hooke y Jeeves. Esa búsqueda por ejes se para en los pliegues del factor, que son los círculos tangentes a un contacto entre capas. Por eso, desde el mejor punto, se mueven otra vez los dos extremos dando a cada par su mejor abertura, que se busca en una dimensión. La poligonal se refina igual, moviendo vértices, siempre cóncava hacia arriba y sin admitir clases de aviso que el inicio no tuviera.

### Talud infinito y Newmark

El talud infinito es cerrado, con cohesión, presión de poros y sismo; la aceleración crítica se despeja. Newmark integra exactamente un registro lineal a trozos: la velocidad es cuadrática en cada tramo y la parada es su primera raíz.

### Comprobaciones

| Caso | Resultado |
| --- | --- |
| Círculo con φ = 0, `su` constante y creciente, contra 400 000 franjas | 2e-7 con 3 y con 50 rebanadas |
| Cuña plana con grieta con agua, `kh`, `kv`, anclaje activo o pasivo, bulbo, y vista desde los dos lados, contra su solución cerrada | 1e-9 en Janbu, Spencer y Morgenstern-Price |
| Talud sumergido con paramento vertical y dos suelos, contra el mismo en seco con pesos sumergidos | 1e-5 en Bishop y 2e-5 en Janbu |
| Fuerzas y momento de la solución completa contra el peso del polígono, con tres funciones `f` | 1e-9 y 1e-7 |
| EM 1110-2-1902, F-11: 1,33 | 1,322. La tabla redondea a kips y lista las anchuras en orden inverso |
| EM 1110-2-1902, F-17, con filtración y agua en el pie: 2,01 | 2,014 |
| Fredlund y Krahn, caso 1: 1,928; 2,080; 2,073; 2,076; Janbu corregido 2,041 | 1,928; 2,076; 2,072; 2,071; 2,022 |
| El mismo con `ru` = 0,25: 1,607; 1,766; 1,761; 1,764; 1,735 | 1,606; 1,759; 1,757; 1,757; 1,711 |
| ACADS 1(a), árbitros 1,00 | Bishop 0,985 y Spencer 0,984 |
| Círculo crítico contra una malla de 121 500 centros y radios con otro Bishop | por debajo de la malla, a menos de 0,3 % |
| Arcilla blanda sobre un estrato duro: círculo crítico con 3, 5 y 8 divisiones contra 4800 círculos tangentes | a menos de 0,2 % |
| Newmark: pulso rectangular cerrado; triángulo contra pasos pequeños | 1e-9 y 1e-5 |

La diferencia de 0,2 % a 0,4 % en Bishop con Fredlund y Krahn viene de la tracción de la cabecera: un cálculo aparte da 2,0756 con ella y 2,0818 sin ella, a los dos lados de 2,080.

Además, 5561 círculos al azar en tres suelos con agua, sismo y grieta (no se guardan): el mismo factor visto desde los dos lados, 2e-13; con 40 rebanadas y con 160, 0,08 % en el peor caso de Bishop. Janbu llegó a 6,6 % en uno con F ≈ 20 000, donde casi nada empuja. Spencer dio en uno 0,283 y 0,165: el momento sobrante puede anularse con dos λ, y se toma el más cercano a cero de los tanteados. En otro caso semejante, F = 0,543 con λ = −0,30 y 40 rebanadas, y 0,735 con λ = 0,34 y 20, 80, 160, 320 o 640. Las dos equilibran la masa y las dos llevan avisos; pasó en uno de 18 972 círculos en suelos al azar. En el 3 % de ellos Spencer no tiene solución: el momento sobrante no cambia de signo para ningún λ entre −2 y 2, y se da error.

### Límites

- Bishop y Fellenius en una poligonal piden un eje a quien llama, porque el resultado depende de él.
- No está el método riguroso de Janbu: supone la línea de empuje y a menudo no converge; Morgenstern-Price da el equilibrio completo.
- La cortante entre rebanadas no se compara con la resistencia del suelo.
- No hay red de filtración: el agua es una línea, con altura vertical o con flujo paralelo a ella. El desembalse rápido está en [ENG-GEO-024](ENG-GEO-024.md). Tampoco hay resistencia anisótropa.
- Las búsquedas son locales desde muchos puntos: ninguna garantiza el mínimo global.

## 2. Licuefacción (`liquefaction`)

`CSR = 0,65·a·(σv/σ'v)·rd`, y una función por correlación, con el nombre de sus autores. Cada una lleva sus propios `rd`, corrección por sobrecarga, finos, `MSF` y `Kσ`: su curva se ajustó con ellos y los autores piden no mezclarlos. Por eso esas piezas no se ofrecen sueltas.

| Función | Ensayo | Fin de la curva | `rd` hasta |
| --- | --- | --- | --- |
| `youd_spt` | `N60` y finos | `(N1)60cs` = 30 | 23 m |
| `youd_cpt` | punta y fuste, con el índice de Robertson y Wride | `qc1Ncs` = 160; índice > 2,6 es arcilla | 23 m |
| `andrus_stokoe` | velocidad de onda y finos | de 200 a 215 m/s según finos | 23 m, el de Youd |
| `boulanger_idriss_spt` y `_cpt` | `N60` o punta, y finos | no tiene | 20 m |

Más abajo hay que dar `rd`, por ejemplo de un análisis de respuesta del terreno. La corrección por sobrecarga de Boulanger e Idriss depende de la resistencia corregida: `C = (Pa/σ'v)^m(C)`. Con `m` decreciente la diferencia cambia de signo una sola vez, y se halla por bisección en [0; 1,7]. Su curva no tiene fin; se entra en ella con 46 golpes o 254 como mucho, que son los límites de `m`.

La ecuación 25 de Youd et al. imprime −2,56 en el exponente de Andrus y Stokoe; su tabla 3 y el informe del NIST corresponden a −3,3, que es lo programado.

El índice de Iwasaki se integra exacto con el factor constante por capa. El asiento es la suma de deformación por espesor, con la deformación de corte límite de Yoshimine; Yi no da límite para factores bajos, y ahí se devuelve sin valor, porque el volumen no crece desde el 8 %.

| Caso | Resultado |
| --- | --- |
| Tres casos de la tabla 3.1 de Boulanger e Idriss, siete valores en cada uno | 1,3 %, y 1,8 % en el CSR, por el redondeo de sus tensiones a 1 kPa |
| Treasure Island, tabla E.2 del NIST | velocidad corregida a 0,5 % y CSR en su última cifra |
| Cada correlación contra las mismas fórmulas en otro programa pequeño, en Python | 1e-9 |
| Los dos lados de cada cambio de fórmula | continuo, o fin de curva donde toca |
| Índice de Iwasaki y asiento, a mano | 1e-12 y 1e-9 |

La fila de Python detecta errores al escribir, no al leer una fórmula; para eso están los casos publicados. No hay caso publicado comprobado para `youd_spt`, `youd_cpt`, `boulanger_idriss_spt` ni el asiento.

### Límites

- Terreno casi horizontal: la corrección por cortante estático `Kα` no está, porque Youd et al. desaconsejan su uso general.
- Ni probabilidad de licuefacción, ni gravas, ni ablandamiento de arcillas, ni desplazamiento lateral.
- El asiento de la arena seca encima del agua no se calcula.

## 3. Pantallas (`sheet_wall`)

### Terreno

Las presiones salen de `earth_pressure::Ground` a cada lado, con la ley activa o pasiva de cada capa. Una capa que no drena se calcula en tensiones totales, sin presión de agua aparte. El agua está quieta a cada lado o rodea la punta: entonces pierde altura por igual en todo el camino, con `i = Δh/(bajada + subida)`, y eso equivale a un agua de peso `γw(1 − i)` detrás y `γw(1 + i)` delante. Si delante pesa más que el suelo, se da error: el fondo se levanta.

La resistencia sin drenaje puede cambiar con la profundidad dentro de una capa, `su(z) = su₀ + g·z` desde su techo: las presiones de Rankine con φ = 0 pasan a `σv ∓ 2·(su₀ + g·z)`, que siguen siendo rectas, así que todo lo demás es exacto igual. Donde se corta la capa, por el agua o por el fondo de la excavación, `su` sigue contando desde el techo de la capa y no desde el corte. Con `2g > γ` la presión activa baja con la profundidad y puede llegar a cero desde arriba: ahí se corta también.

### Equilibrio límite

- `cantilever`: presión neta activa hasta una profundidad `t`, y desde ella una recta hasta la pasiva neta de la punta. Para cada punta se halla `t` con la suma de fuerzas y queda un momento.
- `cantilever_blum`: momento nulo en el punto de giro y una fuerza ahí. Alargarla es cosa de quien llama.
- `free_earth`: momento nulo respecto al apoyo.
- `fixed_earth`: en la punta no hay flecha, giro ni momento, y el apoyo no se mueve: `∫M·(z − s)·dz = 0`, exacta por tramos con Gauss.

Se toma la primera punta que equilibra, entre 400 tanteos más juntos arriba, y se afina por bisección.

### Muelles por fases

Viga de Euler con funciones cúbicas y cuatro puntos de Gauss por tramo. En cada punto hay un muelle por lado:

```text
p = entre pa y pp de { p_anterior + K0·Δσv ± k·(y − y_anterior) }
```

La memoria es la presión de la fase anterior. Los apoyos funcionan igual entre cero y su resistencia; en la fase en que se colocan solo dan su carga inicial. El equilibrio es el mínimo de una energía convexa y se busca con Newton y búsqueda en la línea; si no hay mínimo, el terreno no sostiene la pantalla y se da error. Cortantes y momentos se suman desde arriba con las presiones, no con derivadas de la flecha.

### Fondo

Terzaghi con bloque de 0,7 veces el ancho, Bjerrum y Eide, y sifonamiento. Para una pantalla sola en un suelo sin fin la altura de agua delante es `h/π·Re asen((z + ix)/D)`: gradiente de salida `h/(πD)`, y media bajo el prisma de Terzaghi 0,353961·h. El suelo de más que hay detrás solo frena el agua, así que queda del lado seguro; en una zanja estrecha no.

### Comprobaciones

| Caso | Resultado |
| --- | --- |
| Caltrans 7-1A, voladizo completo: empotramiento 13,526 ft, giro a 3,351 ft, momento 379,90 kip·ft | 2e-4 en longitudes y 1e-3 en momento |
| Caltrans 8-1, apoyo libre: 4,89 ft, momento 22 494 y cortante 8026 | 5e-4, 1e-3 y 2e-3. La fuerza de anclaje impresa, 14 387, no cuadra con sus cortantes, que suman 14 254; sale 14 244 |
| Arena seca: Blum cerrado, apoyo libre por momentos, apoyo fijo con la elástica sumada aparte | 1e-10, 1e-9 y 1e-8 |
| Arcilla en tensiones totales bajo arena con agua, a mano | 1e-9 |
| Arcilla con `su = 20 + 2z` kPa, apoyo libre: momentos y fuerza del apoyo, a mano | 1e-9 |
| Dos arcillas, una que gana y otra que pierde resistencia, cortadas por el agua y por el fondo, contra la suma de 400 000 franjas | 1e-5 en momento y 1e-4 en la fuerza del apoyo |
| `su` que crece más que medio peso: `p = 20 − 5z` kPa, cero a 4 m | 1e-12 |
| Dos fases con `su` creciente contra la misma arcilla en 200 capas | 1e-3 en momento, puntal y pasivo usado |
| Tres fases con dos suelos, agua, puntal con carga y puntal que plastifica, contra diferencias finitas en Python | 0,2 % en flechas y fuerzas; 0,1 % en momento |
| Pantalla de muelles apoyada arriba: se cae al llegar a la profundidad del apoyo libre | entre 0,997 y 1,003 veces |
| Lo mismo en 500 pantallas al azar, con agua, filtración y tres rigideces (no se guardan) | aguantan todas con 1,03 veces el empotramiento y caen todas con 0,97; de 0,25 a 0,1 m de malla cambia 0,3 % la fuerza y 0,8 % el momento |
| Caltrans 10-2, levantamiento del fondo | exacto |

### Límites

- `strength_gradient` cambia las presiones de Rankine. Con `active` o `passive` escritos hay que dividir la capa.
- Muelles independientes: no hay efecto arco ni asiento del trasdós. Eso necesita elementos finitos.
- Las capas son horizontales e iguales a los dos lados; un talud detrás entra solo por los coeficientes.
- Un muelle que perdió el contacto empuja en cuanto la pantalla vuelve: no recuerda el hueco.
- La grieta con agua en arcilla se da como presión añadida.
- La filtración reparte la pérdida por igual a lo largo del camino; con capas de distinta permeabilidad no vale.
- No está la reducción de momentos de Rowe: son curvas empíricas. Tampoco la estabilidad del bloque de anclaje; el círculo o la poligonal de `slope` con el anclaje la cubre.

## 4. Respuesta del terreno (`site_response`)

Con `u = A·e^{ikz} + B·e^{−ikz}` en cada capa, `k = ω/v*`, `v* = √(G*/ρ)` y `α = ρv*/(ρ'v*')`, desde la superficie, donde `A = B`:

```text
A' = ½·[A·(1 + α)·e^{ikh} + B·(1 − α)·e^{−ikh}]
B' = ½·[A·(1 − α)·e^{ikh} + B·(1 + α)·e^{−ikh}]
G* = G·(1 − 2D² + 2iD·√(1 − D²)),   |G*| = G
```

`e^{ikh}` crece con el espesor y el amortiguamiento. Se saca de cada paso y se devuelve como su inverso desde la roca hacia arriba: nada desborda. El registro aflorante divide por `2A` de la roca y el interior por `A + B`. La base rígida es la misma cuenta con el registro interior.

La deformación de cada capa es la de su punto medio, con el máximo en el tiempo. `G` y `D` salen de la curva de quien llama con una fracción de ese máximo, y se repite hasta que cambian menos que la tolerancia. Si no se asienta se da error. La transformada de Fourier es propia, de base dos, con ceros detrás del registro hasta al menos el doble de su longitud.

| Caso | Resultado |
| --- | --- |
| Una capa sobre base rígida, `1/cos kH`, y sobre roca elástica, `1/(cos kH + iα sen kH)`, con amortiguamiento y de 0,3 a 60 Hz, en tamaño y fase | 1e-11 y 1e-10 |
| Capa sin amortiguamiento sobre roca elástica, contra la suma de ondas reflejadas en el tiempo | 1e-6 del máximo |
| Tres suelos con cada capa entera o en 45 partes | 1e-9 |
| Tensión contra la inercia del suelo de encima | 1e-3 |
| El movimiento bajo el suelo, dado como registro interior, devuelve la superficie | 1e-3 del máximo |
| Módulo y amortiguamiento contra la curva a 0,65 de la deformación | 1e-5 |

### Límites

- Un solo módulo y amortiguamiento por capa durante todo el sismo: con deformaciones cercanas al 1 % no es de fiar, y amortigua de más las frecuencias altas.
- Ni presión de poros ni desplazamiento permanente: eso pide un cálculo no lineal en el tiempo.
- No hay un perfil publicado con resultados comprobado: los que se encontraron son resultados de programas, que la sala limpia excluye.
- Las curvas de módulo y amortiguamiento las da quien llama; no hay ninguna incluida.

## 5. Conexión con los formatos

Cuatro métodos `Experimental`, sin estructura. `engine-api/src/{slopes,liquefaction,sheet_walls,site_response}.rs` leen y comprueban, y `run/` llama al núcleo y escribe. No calculan nada propio, salvo aplicar `passive_factor` a la ley pasiva entera de cada capa y tomar el peor sentido de cada registro en Newmark.

- **Dato inválido o falta de solución.** El núcleo da el mismo código a los dos. Para distinguirlos se expusieron sus comprobaciones previas: `Slope::check`, `CircleSearch::check`, `SideForce::check`, `Conditions::check`, `StagedWall::check` y `Column::check`. Lo que falla ahí, o al cortar la masa, es una entrada inválida que nombra su objeto. Lo que falla después es un resultado: `reason` en ese método, el aviso `API-W-GROUND-SOLUTION` y los demás métodos siguen.
- **Obligatorios porque su ausencia no sería segura:** `passive_factor`, `strain_ratio`, `cementation`, `overburden_exponent`, `saturated_unit_weight` con agua, y la medida de cada capa de licuefacción. `fines` vale 0 y `magnitude_scaling`, `idriss`, porque dan la resistencia menor.
- **Límites infinitos:** `strength` ausente en un puntal es que no plastifica; `length` ausente en `bottoms`, una zanja sin fin; `terzaghi` ausente en el resultado, que el terreno de al lado se sostiene solo.
- **Cortante de las fases:** `WallPoint` gana `shear_above`, porque en un apoyo el mayor cortante puede estar justo encima.
- **Hormigón:** las pantallas dan momento y cortante en estaciones y no los comparan con una sección. Las funciones que lo hacen en los muros dependen de sus casos y de sus partes; `concreteSections` acepta esas fuerzas.

`geotechnics.rs` compara por la interfaz pública: un círculo en arcilla y su aceleración crítica contra una suma independiente de momentos, talud infinito y Newmark, un punto de Youd et al., Blum y apoyo libre, fondo, sifonamiento y longitud libre, y la función de transferencia de una capa, todos a mano; además unidades y errores.
