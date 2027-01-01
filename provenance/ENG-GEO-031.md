# Bitácora de sala limpia · ENG-GEO-031

- Ticket / PR: MAM-1055, vigas de enlace con peso, diagramas y dos vigas en una zapata. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6, subagente · 2027-01-01.
- Rol: implementador.
- Contrato implementado: `Straps` en `engine_geo::footing`; `weight` en `foundations.straps`; `stations` y `results_by_case` en `concrete_design.straps`, con `section` opcional; `cases` y `force_diagrams` en `concrete_straps`.
- Fuentes permitidas usadas: ninguna nueva. Equilibrio, la viga de [ENG-GEO-011](ENG-GEO-011.md) y la búsqueda de [ENG-GEO-019](ENG-GEO-019.md).
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: cuentas a mano en `crates/engine-geo/tests/combined.rs` y `crates/engine-api/tests/combined_footings.rs`, y fuerza bruta sobre los vértices.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Zapata con dos vigas

Se mantienen las hipótesis de ENG-GEO-011: vigas rígidas de centro a centro, sin torsión ni suelo debajo, y la fuerza del suelo centrada a lo largo de cada una. `T` es el vector del momento de la columna respecto al centro de su zapata, con componentes que aprietan hacia x e y: `T = (n·dx + my, n·dy − mx)`.

- **Una viga, según `e`.** Toma `m = T·e`. Lo que va en la otra dirección lo toma el suelo.
- **Dos vigas, según `e₁` y `e₂`.** El suelo queda centrado en las dos direcciones, así que `m₁e₁ + m₂e₂ = T`. Con `a × b = a_x·b_y − a_y·b_x`: `m₁ = T × e₂/(e₁ × e₂)` y `m₂ = e₁ × T/(e₁ × e₂)`. Si son perpendiculares, cada una toma la componente en su dirección. La presión es uniforme.

Cada zapata se resuelve sola, así que un anillo de vigas también es estático. Con los momentos `m_a` y `m_b` de sus extremos y una carga `W` a `s` del primero, una viga de largo `L` empuja hacia abajo la segunda zapata con `(m_a + m_b + W·s)/L` y la primera con `W` menos eso. El suelo da a cada zapata lo que empujan su columna y sus vigas.

**Peso.** `W = w·luz libre`, en el medio de la luz entre los bordes de las dos zapatas, medida según la viga. Lleva el factor de `weight_factors`, como el de las zapatas.

**Diagrama.** Sobre una zapata, la sección corta la viga y la zapata juntas. La otra viga entra en el centro de la zapata con su empuje y con `−m₂·(e₁·e₂)`: ahí saltan las fuerzas. No cuenta como columna, así que no se descarta ninguna sección junto a ella, y se compara a los dos lados.

## 2. Lo que el equilibrio no resuelve

Con tres vigas, o dos en línea, una zapata tiene más incógnitas que ecuaciones. El motor lo rechaza.

El suelo solo no basta. `base_springs` da el resorte de cada zapata, pero el reparto depende también de `E·I` de la viga, que no está en la entrada. Suponerla rígida no es seguro. Tres zapatas de 2 m × 2 m cada 5 m, sobre resortes de 67 MN/m (`G` = 10 MPa, `ν` = 0,3), con 600, 1200 y 600 kN y una viga de 0,4 m × 0,7 m con `E` = 25 GPa:

| Viga | Extremos, kN | Centro, kN | Momento en el centro, kN·m |
|---|---|---|---|
| Rígida | 800 | 800 | 1000 |
| Sección bruta | 647 | 1106 | 235 |
| 0,35 de la bruta | 619 | 1161 | 97 |

La viga rígida deja la zapata del centro con un 28 % menos de carga que la de sección bruta y pide cuatro veces más momento. Las salidas son: las vigas como barras del modelo sobre `base_springs`, que ya se puede; un dato nuevo con su `E·I`; o que quien llama declare una articulación en la zapata del centro, que vuelve estático el caso.

**30°.** Cerca de la misma recta, la solución de dos ecuaciones existe pero no sirve: los momentos de las dos vigas crecen como `1/sen` del ángulo entre ellas y se anulan entre sí, mientras el suelo y la rigidez reparten de verdad. A 30° no pasan de dos veces `T`. Es un límite elegido, no una ley.

## 3. Espectro

Las variables son las cinco fuerzas de cada columna de todas las zapatas unidas. Con la base en contacto todo es lineal en ellas y el extremo de cada sección está en un vértice, que la búsqueda de ENG-GEO-019 halla de forma exacta. Se busca en cada punto del diagrama, a los dos lados de un salto, con los dos signos de cortante y de momento. Los dos valores de una sección no son simultáneos, ni los de dos secciones.

Si en algún estado una zapata del grupo se levanta o vuelca, el caso va a `unstable` en todas las vigas del grupo y no tiene diagrama: sin una zapata, la estática de las demás es otra.

## 4. Comprobaciones

- Peso: 800 y 1200 kN a 5,2 m, con 7 kN/m en 3,15 m de luz. `R₁` sube 11,98 kN y `R₂`, 10,07 kN. Cortante y momento en la luz, en tres direcciones del plano.
- Esquina de 600 kN a (−0,5; −0,5) m, con vigas de 5 y 4 m: 735 kN y presión uniforme. Otra asimétrica, a (−0,5; −0,6) m, con momentos, pesos distintos en cada viga, la segunda en sentido contrario y las otras dos columnas descentradas, en tres direcciones.
- Vigas a 120°, con las dos ecuaciones a mano. Anillo de cuatro zapatas: fuerza y momentos totales.
- Mayor momento y cortante contra 4001 secciones; los dos extremos de cada viga quedan en cero.
- Diagrama sin sección, en SI y kN-m: bordes, caras, los dos lados de cada columna y el máximo donde se anula el cortante.
- `cases` y `force_diagrams` de dos casos iguales, bit a bit, a los de un documento por caso; un tercero que levanta una zapata.
- Espectro en la esquina: presión y extremos de una sección contra la suma a mano de los de las tres columnas.
- Fuerza bruta: 80 grupos al azar, de tres zapatas en esquina y de cuatro en anillo, con ángulos de 45° a 135°, zapatas paralelas u oblicuas a las vigas y ocho fuerzas que oscilan, contra los 256 vértices calculados uno a uno; en 50 hay despegue. Presión, uso a flexión y a cortante y los dos extremos de cada sección del diagrama: ningún vértice superó a la búsqueda en más de 6e-13. Con despegue, la búsqueda halla estados entre vértices hasta un 0,7 % peores. Prueba temporal, sin guardar.
- A 29° de la misma recta se rechaza y a 31° se resuelve.
- Tiempo nativo con vaivén, sección y 11 secciones por viga, en anillos de 3, 4, 6, 8 y 10 zapatas: 0,24, 0,49, 1,2, 2,7 y 4,6 s. Todas las fuerzas del grupo entran en cada búsqueda. Medido en una máquina compartida.

## 5. Límites

- Una zapata con más de dos vigas, o dos en línea (sección 2).
- Equilibrio con vigas rígidas: no se comprueba su rigidez ni que las zapatas asienten igual.
- Sin torsión en las vigas. Con una sola, el momento transversal de la columna va al suelo.
- La fuerza horizontal de cada zapata se queda en ella: las vigas no la reparten ni llevan axil.
- El ancho de la otra viga no se conoce, y su empuje entra en un punto.
