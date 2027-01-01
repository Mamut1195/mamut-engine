# Bitácora de sala limpia · ENG-ANL-019

- Ticket / PR: MAM-1055, construcción por etapas y acortamiento de columnas. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulo `stages` de `engine-analysis` y método `stagedConstruction`. La fluencia está en [ENG-ANL-020](ENG-ANL-020.md) y los tendones en [ENG-ANL-021](ENG-ANL-021.md).
- Fuentes permitidas usadas: ninguna leída para este ticket. Lo que es conocimiento general va marcado así.
- Derivaciones propias: todas las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-analysis/tests/stages.rs` y `crates/engine-api/tests/staged.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Una estructura que se construye por partes no tiene los esfuerzos de la que aparece de golpe. En cada etapa entran y salen barras, muelles, láminas y apoyos, actúan cargas, se mueven apoyos y se tesan tendones. Cada pieza nace sin tensión sobre la posición que tienen entonces sus nudos.

## 2. Estado de una pieza

Cada pieza guarda el desplazamiento elástico `w` cuyas tensiones, con el módulo del modelo, son las reales, y sus cargas acumuladas. Con la rigidez `K₀` del elemento, sus fuerzas en los nudos son `K₀ w − P`, y sus secciones salen de `Element::recover(w, cargas)`. Así sirve para cualquier elemento lineal sin tocarlo.

En un cambio súbito `Δw = r Δu`, con `r` el módulo de ese día entre el del modelo. Una pieza nueva empieza con `w = 0`, sea cual sea la posición de sus nudos: nace sin tensión.

## 3. Equilibrio

En cada paso se escribe con las fuerzas totales, no con sus cambios:

```text
Σ r K₀ Δu = F_total + Σ P − Σ K₀ w
```

- Quitar una pieza la saca de las dos sumas: su fuerza queda sin equilibrar y pasa al resto.
- Quitar un apoyo deja libre su grado de libertad, con el mismo efecto que aplicar su reacción al revés.
- Los errores de un paso se corrigen en el siguiente. Se rechaza un desequilibrio mayor que 1e-7 de las fuerzas internas.

Los grados de libertad que ninguna pieza alcanza quedan quietos. Un diafragma une solo los nudos que ya existen. Una carga sobre lo que no existe no actúa, y si un caso no carga nada en su etapa es un error.

## 4. Posición de los nudos nuevos

`design`: empiezan en su sitio de los planos, que es nivelar cada piso al construirlo. `deformed`: siguen a la estructura deformada. Para esto último se da a las piezas nuevas, sin cargas, la forma de menor energía que une los nudos que ya estaban; si solo se unen por un extremo, es un movimiento rígido exacto. La posición cambia los desplazamientos y, sin segundo orden, no los esfuerzos.

## 5. Acortamiento de columnas

Con `z` hacia arriba y cada nudo en su nivel de diseño al construirlo: `after` es lo que baja desde entonces; para que acabe en su nivel hay que construirlo `raised = after` más alto. La columna de debajo se apoya en un nudo que se construyó `raised₋₁` más alto y ya ha bajado `before`, así que mide `longer = raised − raised₋₁ + before` más.

## 6. Combinaciones

El estado de una etapa se separa en dos que suman: el efecto de los tendones desde que se tesaron, que se sigue aparte con las mismas matrices, y lo demás. Una combinación da un factor a cada uno y añade cargas que actúan sobre la estructura de esa etapa y se van. Con segundo orden vale el apartado 8.

## 7. Comprobaciones

Errores relativos medidos el 2026-12-25 con las pruebas de depuración, salvo donde se da la unidad.

| Caso | Referencia | Error |
| --- | --- | --- |
| Pórtico asimétrico con asiento, temperatura, carga puntual y barra dividida, en una etapa | `StaticLinear` | 7e-14 |
| Edificio con láminas, diafragmas, cercha y temperaturas, en una etapa | `linearStatic` | 6e-14 m; 2e-5 N en fuerzas de hasta 180 kN |
| Columna de tres tramos desiguales con peso propio | Suma a mano; con las longitudes corregidas acaba a 12 m | 2e-16 |
| Viga de 6 y 9 m construida por vanos | Ecuación de tres momentos | 0 en binary64 |
| Tramo nuevo en la punta de un voladizo deformado | Flecha y giro a mano | 6e-16 |
| Retirar un puntal, como barra y como apoyo | La estructura sin él | 3e-14 |

## 8. Segundo orden

Opción `second_order`, apagada por defecto; sin ella el cálculo es el de los apartados anteriores, con las mismas operaciones. Con ella el equilibrio al final de cada paso es

```text
Σ [K₀ w + Kg(N) d] = F_total + Σ P
```

- `Kg` es la que ya tienen los elementos (`loaded_geometric_stiffness`), con el axil `N` acumulado en ese momento, que incluye el de las cargas en el vano y el de las deformaciones impuestas.
- **`d` es el desplazamiento total de los nudos** desde el plano, no solo el que hay desde que nació la pieza. Una barra que nace en la posición de los planos es recta entre sus nudos: `d` toma sus traslaciones y el giro de esa recta, y después suma lo que giran los nudos. Una que nace `deformed` sigue también sus giros. En ningún caso nace con tensión. En las láminas se toman enteros los desplazamientos de los nudos.
- **Tendones.** Un tendón dentro de su pieza se mueve con la sección. Su tracción `T` suma `+∫T v'²` y la compresión que causa, `−∫T v'²`: se anulan, y solo desestabiliza el axil exterior. Por eso `N` es el de toda la sección, pieza más tendones. En una barra, cada tramo aporta los desplazamientos `r` cuyo axil es 1 en el tramo y 0 fuera, y `Kg` se evalúa con `w + Σ T r`. En una lámina se suma `T ∫ (∂N/∂s)ᵀ(∂N/∂s) ds` a lo largo de cada cuerda, exacta porque las funciones de forma son como mucho cuadráticas en ella. Vale igual sin adherencia, porque la vaina obliga al tendón a seguir la pieza. Un cable exterior que solo toca en sus extremos sí es una carga: hay que darlo como barra.
- **Pandeo lateral con torsión.** En las barras de D3 se suma lo que hacen los cortantes, los momentos y la torsión. Con los giros `ϑ = (θ, β, γ)` como vector, la segunda variación del trabajo de los esfuerzos de una sección, `n₀·[−ϑ×u′ + ½ϑ×(ϑ×e₁)] − ½ m₀·(ϑ×ϑ′)`, deja además del término de `N`

```text
∫ Vy(θw′ + ½θβ) + Vz(½θγ − θv′) − ½T(βγ′ − γβ′) − ½My(γθ′ − θγ′) − ½Mz(θβ′ − βθ′) dx
```

  Sin cortante, `β = −w′` y `γ = v′`, y por partes queda la energía clásica `∫ My θ v″` más medio momento en los extremos. Ese medio es el de un momento semitangencial: como todas las barras de un nudo miden el giro con el mismo vector, sus términos se suman bien con cualquier ángulo. Un momento aplicado en un nudo también es semitangencial. Se integra con cuatro puntos de Gauss entre los puntos donde cambian las cargas. Se omite el cortante que se inclina a lo largo de la barra, del orden de `Vγ`: con él, el axil se mediría en el eje girado y no en el del plano. El brazo rígido `a` con la fuerza `F` de su extremo suma `½(F⊥ aᵀ + a F⊥ᵀ)`.
  - El alabeo, el centro de cortante y la altura de las cargas están en el apartado 10.
  - Los esfuerzos son los de la pieza con sus tendones, porque el momento de un tendón excéntrico lo equilibra el propio tendón y no hace volcar la viga.
  - Los momentos de las estaciones son los de los ejes girados de cada sección: en una viga que vuelca aparecen el momento débil `−θ My` y la torsión. Salen del equilibrio en la posición desplazada.
  - Está en `lateral_stiffness` y `lateral_recover` de `Element`, que solo llaman las etapas. `pDelta`, `pDeltaCombinations`, el pandeo y los análisis no lineales siguen solo con `N`. No es un error en lo que dicen calcular, el efecto del axil, pero no ven volcar una viga. Si se les añadiera, el factor de pandeo bajaría en las estructuras con vigas estrechas sin arriostrar, y en el edificio de la prueba, sin vigas así, las reacciones cambiarían menos de 500 N con cargas de 1e5 N.
- **Muelles.** Un muelle entre dos nudos separados una distancia `L`, en la dirección `n`, suma `N/L (I − n nᵀ)` a las traslaciones de los dos, también a las que el muelle no tiene. `N` es la parte de su fuerza a lo largo de `n`: si su eje no coincide con la línea de los nudos, la otra parte no gira, como en el cálculo lineal. Es la rigidez de un puntal o un tirante con los extremos articulados. No la tienen los muelles al suelo, los de longitud cero ni los de giro. Una traslación que ninguna otra pieza sujeta se toma como quieta, igual que sin segundo orden; si un apoyo la sujeta, da su reacción. En los resultados, la fuerza del muelle sigue en su eje, y la parte transversal está en las reacciones y en los cortes de planta.
- **Iteración.** Cada corrección resuelve el residuo de las fuerzas totales con el factor de `Σ r K₀ + Kg`. El factor se renueva si `Kg` cambia más del 1 % o si la convergencia es lenta. Acaba con una corrección en energía de 1e-13, o la que permita el redondeo, y el equilibrio se comprueba después con el mismo criterio que sin segundo orden. La fuerza de los tendones entra en la misma iteración.
- **Estabilidad.** La inercia de `Σ r K₀ + Kg` al final de cada paso no puede tener valores negativos. Si los tiene, el error `ENG-E-0006` dice la etapa o la combinación, y el instante o los dos tiempos entre los que ocurre. Si la estructura resiste ahora pero no cuando acabe la fluencia, avisa `API-W-LONG-TERM-BUCKLING`: [ENG-ANL-020](ENG-ANL-020.md), apartado 5.
- **Esfuerzos.** `geometric_recover` añade a las estaciones los momentos de `N` sobre la deformada, y se buscan los puntos donde gira el diagrama. El cambio de una etapa es el estado de ahora menos el de antes, también en esa parte.
- **Equilibrio global.** Los momentos se toman sobre la estructura desplazada: se suma el de `Kg d`.
- **Combinaciones.** La superposición no vale. Con los dos factores 1, las cargas actúan sobre el estado de la etapa. Con otros, se repite la obra desde el principio con cargas, asientos y retracción por `factor` y con las fuerzas que tuvieron los tendones, paso a paso, por `prestress_factor`; después actúan las cargas de la combinación, y los tendones siguen su deformación. Cuando las fuerzas son pequeñas da la superposición.
- **Diseño.** `concrete_members::bends_once` acepta la esbeltez del diseño con las etapas sin segundo orden y la rechaza con él. Con tendones pide combinaciones con `primary` = false: el axil de la pieza sin el tendón contaría como carga exterior.

| Caso | Referencia | Error |
| --- | --- | --- |
| Edificio con láminas, diafragmas, cercha y temperaturas, en una etapa | `pDeltaCombinations`, con la deriva un 12 % mayor que la lineal | menos de 2e-5 m y 500 N, que son los términos de momentos, cortantes y torsión |
| Pórtico plano asimétrico en una etapa | `pDeltaCombinations` | menos de 1e-9 m y 0,1 N |
| Voladizo con carga lateral y axil del 60 % del crítico, y con tracción del 90 % | Ecuación de la viga-columna, ocho partes | 2e-6 |
| Columna construida sobre otra ya desplazada, en las dos posiciones | Integración propia de Runge y Kutta de las dos ecuaciones | 3e-7 |
| Pórtico asimétrico al que se quita un puntal | Momentos en la posición desplazada | 7e-6 |
| Columna con tendón recto de tres veces su carga crítica, con y sin adherencia, sola y con carga exterior | La misma columna sin tendón | 1e-9 |
| Tendón excéntrico de dos veces la carga crítica, a los dos lados | `T e L²/(2EI)` | 2e-9 |
| Banda de láminas con ese tendón | La misma sin tendón | 0,3 % sola y 1 % con carga exterior |
| Viga con flexión uniforme entre horquillas, los dos signos, 16 partes | `π√(EIz GJ)/L` | 0,16 %, por exceso |
| La misma con carga central en el eje | `16,94 √(EIz GJ)/L²` | 0,2 % |
| Voladizo con carga en la punta | `4,013 √(EIz GJ)/L²` | 0,1 % |
| Dos barras en ángulo recto con fuerza en la punta en dos direcciones, momento, y todo a la vez, con los dos signos | Integración propia de las ecuaciones de la barra en ejes espaciales, donde no hay que elegir cómo medir los giros | menos de 0,4 % |
| Voladizo con la carga 0,35 m por encima y por debajo del eje, con un poste y con brazos rígidos | La misma integración | menos de 0,4 % |
| Viga con flexión uniforme al 75 % y al −40 % de la crítica y un momento débil de la milésima parte: giro, momento débil y torsión | `θ″ + k²θ = k² m/M` | menos de 0,6 % |
| Viga con un tendón acodado cuyo momento es de veinte a treinta veces el crítico | La misma sin tendón | menos de 0,1 % |
| Puntal y tirante verticales de muelle, con la cabeza en muelles de los ejes, en D2 y D3 | A mano: `u = H/(kₓ + N/L)`, y pandeo entre 0,999 y 1,001 de `kₓ L` | 1e-9 |
| Puntal inclinado, con el eje del muelle en la línea y girado de ella | Equilibrio de su cabeza en la posición desplazada | 1e-9 |
| Muelles de longitud cero y de giro | Cálculo sin segundo orden | 1e-12 |
| Combinaciones con factores 1 y 1,4 | La obra calculada con esas cargas | 5e-14 |
| Combinaciones con tendón y fuerzas pequeñas | Superposición | 2e-12 |

Coste añadido, en release y en la misma máquina, sin y con la opción: un marco con 525 nudos y 1.300 barras, de 3,7 a 19,3 s; vigas con tendones, de 0,46 a 1,8 s. Incluye pasar de una a dos partes por barra. Sin la opción el tiempo no cambia. Los términos de momentos, cortantes y torsión, añadidos después, suman la mitad en ese marco: de 20 a 30 s, medidos seguidos.

Dentro de la prueba, la carga exterior que hace pandear la columna está entre el 99 y el 101 % de la crítica, con el tendón o sin él, y la misma fuerza aplicada desde fuera la hace pandear.

## 9. Límites

- Giros pequeños. Los ejes de los elementos no giran, y no se cuenta lo que una barra pierde de longitud al curvarse, `∫θ²/2`. Medido en un voladizo de ocho partes con una fuerza lateral en la punta, contra la solución exacta `θ″ = −H cos θ − P sin θ` integrada en la prueba, el desplazamiento lateral de la punta tiene ese error cuando el giro que da el motor es, en rad:

  | Axil entre el crítico | −0,5 | 0 | 0,5 | 0,8 | 0,95 |
  | --- | --- | --- | --- | --- | --- |
  | 1 % | 0,155 | 0,149 | 0,132 | 0,103 | 0,060 |
  | 5 % | 0,351 | 0,338 | 0,302 | 0,238 | 0,139 |

  Con un momento en la punta en vez de la fuerza los giros son mayores o iguales. El error crece con el cuadrado del giro. `API-W-LARGE-ROTATION` avisa desde 0,1 rad, el del 1 % hasta el 80 % de la carga crítica, y dice 5 % desde 0,23. Mira los giros de los nudos y de la línea entre los extremos de cada barra y muelle, con segundo orden y sin él; no los de los nudos interiores de `member_parts`. `API-W-LARGE-DISPLACEMENT` ya avisaba, pero solo si un nudo se mueve más que todo el modelo.
- El segundo orden entre los nudos de una barra depende de `member_parts`: 2 por defecto con esta opción. La carga de vuelco sale por exceso, del lado inseguro: en una barra sin alabeo, 10 % con 2 partes, 2,7 % con 4 y 0,8 % con 8; con alabeo, lo que dice el apartado 10. Con una parte no se ve el vuelco entre los nudos.
- **Perfiles sin sus datos.** Si la sección no da alabeo ni centro de cortante, la barra solo tiene la torsión de Saint-Venant y sus cargas actúan en el eje. Entonces, frente a la barra con alabeo de `engine-design` (`ThinBar`), el momento crítico queda del lado seguro en perfiles con dos ejes de simetría cargados en el eje, y del inseguro con la carga por encima, hasta 1,33 veces el real, y en los que tienen un solo eje y comprimen su lado pequeño, hasta 1,67 con flexión uniforme y 2,26 con carga central y dos partes. Tampoco se ve el pandeo por torsión pura. En secciones macizas y cerradas no importa. El apartado 10 lo quita.
- **Extremos con alabeo libre.** Es el lado seguro. La carga con el alabeo impedido en el empotramiento, entre la que da el motor, en un voladizo con carga en la punta: I 300×150, 1,95 con 3 m y 1,39 con 8 m; U 300×100, 1,54 y 1,21; I de alas desiguales, hasta 2,26 y 1,41; angular 200×100×12, 1,08 y 1,02. En una viga continua cada tramo se alabea también libremente en sus nudos.
- Las láminas y los muelles de giro no tienen términos de sus momentos.
- Si la inercia débil no es pequeña frente a la fuerte, la iteración puede parar con `ENG-E-0007` un poco antes de la carga de vuelco. En un voladizo con una relación de 0,3 converge al 80 % y no al 90 %, cuando ya baja una quinta parte de su luz.
- Elementos lineales. Las barras de fibras, los muelles no lineales y los lechos que solo comprimen se rechazan. Sumarles las etapas exige un Newton con piezas que nacen a mitad de la historia.
- Una pieza retirada no vuelve con el mismo identificador.

## 10. Alabeo, centro de cortante y altura de la carga

`ThinWalledFrame3D`, de `engine-elements-frame3d`. Datos de la sección, en ejes principales desde el centroide: `Iw`, el centro de cortante `(ys, zs)` y `βy = ∫y(y²+z²)dA/Iz − 2ys`, `βz = ∫z(y²+z²)dA/Iy − 2zs`. Son conocimiento general de barras de pared delgada; lo que sigue se dedujo aquí y no se consultó ninguna fuente para este apartado.

**Cinemática.** Los nudos siguen en la línea de centroides, donde actúa el axil. Un punto `(y, z)` de la sección se mueve `v_s − (z−zs)θ` y `w_s + (y−ys)θ`, así que el centroide lo hace `v = v_s + zs θ`, `w = w_s − ys θ`. La energía elástica se separa en esas variables:

```text
½∫ EA u′² + EIz v_s″² + EIy w_s″² + GJ θ′² + E Iw θ″² dx
```

**Incógnitas.** `θ` es un cúbico en cada parte, con `θ′` en sus extremos. Las partes de una barra dividida comparten el `θ′` de su unión, que es la continuidad del alabeo, y la barra lo condensa con la rigidez elástica; en los extremos queda libre. Hacia fuera sigue teniendo seis grados de libertad por nudo. Condensar con la rigidez elástica, sin `Kg`, es proyectar `Kg` sobre la forma elástica: la carga crítica sale por exceso. Con alabeo libre y una sola parte `θ` es lineal, y la rigidez es la de siempre, `GJ/L`.

**Axil y momentos.** Con las tensiones `σ` de la barra antes de volcar, el término de segundo orden es

```text
½∫∫ σ[(v′ − zθ′)² + (w′ + yθ′)²] dA dx
 = ½∫ N(v′² + w′²) + [N(Iy+Iz)/A + My·∫z r²dA/Iy − Mz·∫y r²dA/Iz] θ′² − 2θ′(My v′ + Mz w′) dx
```

con `My = ∫zσ`, `Mz = −∫yσ` y `v`, `w` las del centroide. En `θ′(My v′ + Mz w′)` se cambian `v′ = v_s′ + zs θ′` y `w′ = w_s′ − ys θ′`: salen `−My zs θ′²` y `+Mz ys θ′²`, que convierten las dos integrales en `βz` y `βy`. Queda el mismo término lateral del apartado 8, con los giros `−w_s′` y `v_s′` de la flexión, más

```text
½∫ [N(Iy+Iz)/A + My βz − Mz βy] θ′² dx
```

Con los nudos en el centroide, los términos cruzados de `N` con el centro de cortante salen solos de `½N(v′² + w′²)`.

**Altura de la carga.** Una fuerza `F` en el punto `a` desde el centroide hace el par `a × F` y, cuando la sección gira `ϑ`, su punto baja en segundo orden `½ϑ×(ϑ×a)`: suma a la energía `½[ϑ²(a·F) − (ϑ·a)(ϑ·F)]`. Es `MemberLoad::Eccentric`; lo reciben las cargas repartidas y puntuales del vano, también las de `area_loads`. El peso propio actúa en el centroide. Una carga puntual que cae en una unión de dos partes lleva a esa unión su par y este término.

**Quién lo usa.** El cálculo lineal, los modos, los espectros y las historias lineales, con la masa de `v`, `w` y `θ` del centroide. `pDelta`, `pDeltaCombinations` y `buckling.linear`, con la parte de `N`: ven el pandeo por torsión y por flexión y torsión, y el par de una carga excéntrica, pero no el término en `ϑ²` de su altura ni el de los momentos, como hasta ahora. Las etapas con `second_order`, con todo. La barra no lineal en D3 (`second_order` de `nonlinearStatic`, `pushover` y `timeHistory`, rótulas y fibras), Winkler, cerchas y D2 lo rechazan con `ENG-E-0013` y el número de la barra; `movingLoads` rechaza `load_point` en las barras de su línea.

**Lo que da el pandeo.** `twist_rate` es el `θ′` de cada unión y `end_twist_rates` el de los extremos, recuperados de los giros con la misma condensación, así que son los del modo que se resolvió y el mismo valor para las dos partes que se tocan. No entran en `matrices`, porque están condensados; con los seis movimientos de cada unión, `K·φ = −λ·Kg·φ` se cumple fila a fila con un residuo de 10⁻¹². En una columna entre horquillas, `θ = sen(πx/L)`, quedan un 0,45 % por debajo de `(π/L) cos(πx/L)` con 4 partes: es lo que cuesta condensar sin `Kg`.

**Datos desde el perfil.** `profile` de la sección da los nueve valores con `engine_design::steel::Profile`, el de `steelMembers`; el elemento no depende de ese paquete. Un perfil cuyos ejes principales no son `y` y `z`, como un angular, da error con sus valores principales y el ángulo.

**Errores.** Viga entre horquillas, motor entre `ThinBar`, con las matrices del elemento y seis perfiles, con canto, ancho, espesor del ala y del alma en mm. Cargas: flexión uniforme, puntual en el centro y repartida, las dos encima, en el centroide y debajo del eje a medio canto; los dos signos; axil solo, y axil con flexión; luces de 3, 6, 9 y 12 m; barra según X y girada en el espacio, que da lo mismo.

Cada casilla: antes, con 2 partes → ahora, con 2 y con 4.

| Perfil | Carga | L = 3 m | 6 m | 9 m | 12 m |
| --- | --- | --- | --- | --- | --- |
| I 300×150×10,7×7,1 | uniforme | 0,60 → 1,011; 1,000 | 0,88 → 1,012; 1,000 | 0,98 → 1,016; 1,000 | 1,03 → 1,019; 1,001 |
| I 600×220×19×12 | uniforme | 0,41 → 1,010; 1,000 | 0,69 → 1,011; 1,000 | 0,85 → 1,012; 1,000 | 0,94 → 1,014; 1,000 |
| H 200×200×15×9 | uniforme | 0,78 → 1,011; 1,000 | 0,98 → 1,016; 1,000 | 1,05 → 1,021; 1,001 | 1,07 → 1,026; 1,001 |
| U 300×100×16×10 | uniforme | 0,85 → 1,012; 1,000 | 1,02 → 1,018; 1,001 | 1,06 → 1,025; 1,001 | 1,08 → 1,029; 1,001 |
| I 300×150×10,7×7,1 | central arriba | 0,93 → 1,003; 1,000 | 1,20 → 1,005; 1,000 | 1,24 → 1,008; 1,001 | 1,23 → 1,010; 1,001 |
| I 600×220×19×12 | central arriba | 0,66 → 1,003; 1,000 | 1,03 → 1,004; 1,000 | 1,18 → 1,005; 1,000 | 1,22 → 1,006; 1,001 |
| H 200×200×15×9 | central arriba | 1,14 → 1,004; 1,000 | 1,25 → 1,008; 1,001 | 1,23 → 1,011; 1,001 | 1,21 → 1,013; 1,001 |
| U 300×100×16×10 | central arriba | 1,27 → 1,005; 1,000 | 1,29 → 1,009; 1,001 | 1,25 → 1,013; 1,001 | 1,21 → 1,015; 1,002 |
| I 300×150×10,7×7,1 | central en el eje | 0,58 → 1,007; 1,001 | 0,84 → 1,008; 1,001 | 0,95 → 1,009; 1,001 | 0,99 → 1,011; 1,001 |
| I 300×150×10,7×7,1 | central abajo | 0,36 → 1,018; 1,002 | 0,60 → 1,016; 1,002 | 0,73 → 1,016; 1,002 | 0,81 → 1,017; 1,003 |
| H 200×200×15×9 | central en el eje | 0,75 → 1,007; 1,001 | 0,95 → 1,009; 1,001 | 1,01 → 1,012; 1,001 | 1,03 → 1,014; 1,002 |
| H 200×200×15×9 | central abajo | 0,49 → 1,018; 1,002 | 0,72 → 1,017; 1,003 | 0,83 → 1,017; 1,003 | 0,89 → 1,018; 1,003 |
| I de 350 con alas de 200 y 100 | uniforme, el ala pequeña comprimida | 1,58 → 1,012; 1,000 | 1,64 → 1,016; 1,000 | 1,53 → 1,020; 1,001 | 1,44 → 1,023; 1,001 |
| I de 350 con alas de 200 y 100 | uniforme, al revés | 0,34 → 1,010; 1,000 | 0,56 → 1,013; 1,000 | 0,70 → 1,019; 1,001 | 0,78 → 1,025; 1,001 |
| I de 350 con alas de 200 y 100 | central hacia el ala grande, en el lado pequeño | 2,26 → 1,004; 1,001 | 2,21 → 1,012; 1,002 | 1,96 → 1,018; 1,002 | 1,77 → 1,020; 1,003 |
| I de 350 con alas de 200 y 100 | central hacia el ala grande, en el eje | 1,41 → 1,006; 1,002 | 1,52 → 1,011; 1,002 | 1,45 → 1,014; 1,003 | 1,38 → 1,015; 1,003 |
| I de 350 con alas de 200 y 100 | central hacia el ala grande, en ella | 0,75 → 1,010; 1,006 | 0,97 → 1,011; 1,006 | 1,04 → 1,011; 1,006 | 1,06 → 1,011; 1,006 |
| I de 350 con alas de 200 y 100 | central desde el ala grande, en ella | 0,67 → 1,021; 1,003 | 0,89 → 1,023; 1,002 | 0,97 → 1,025; 1,002 | 1,00 → 1,027; 1,002 |
| I de 350 con alas de 200 y 100 | central desde el ala grande, en el eje | 0,36 → 1,051; 1,004 | 0,58 → 1,046; 1,003 | 0,71 → 1,043; 1,002 | 0,78 → 1,041; 1,002 |
| I de 350 con alas de 200 y 100 | central desde el ala grande, en el lado pequeño | 0,23 → 1,094; 1,006 | 0,42 → 1,083; 1,006 | 0,54 → 1,073; 1,005 | 0,63 → 1,066; 1,005 |
| T 150×150×15×10 | uniforme, el alma comprimida | 1,56 → 1,026; 1,002 | 1,32 → 1,032; 1,003 | 1,24 → 1,035; 1,003 | 1,21 → 1,036; 1,003 |
| T 150×150×15×10 | uniforme, al revés | 0,78 → 1,052; 1,004 | 0,92 → 1,046; 1,004 | 0,98 → 1,044; 1,004 | 1,01 → 1,043; 1,004 |
| T 150×150×15×10 | central hacia el ala grande, en el lado del alma | 2,10 → 1,060; 1,017 | 1,51 → 1,030; 1,010 | 1,34 → 1,021; 1,007 | 1,27 → 1,018; 1,006 |
| T 150×150×15×10 | central hacia el ala grande, en el eje | 1,51 → 1,036; 1,008 | 1,26 → 1,016; 1,006 | 1,19 → 1,015; 1,005 | 1,16 → 1,015; 1,005 |
| T 150×150×15×10 | central hacia el ala grande, en ella | 1,06 → 1,025; 1,020 | 1,06 → 1,013; 1,010 | 1,06 → 1,014; 1,008 | 1,06 → 1,015; 1,007 |
| T 150×150×15×10 | central desde el ala grande, en ella | 1,12 → 1,054; 1,007 | 1,09 → 1,035; 1,005 | 1,09 → 1,029; 1,004 | 1,08 → 1,027; 1,004 |
| T 150×150×15×10 | central desde el ala grande, en el eje | 0,82 → 1,079; 1,009 | 0,93 → 1,043; 1,006 | 0,97 → 1,034; 1,005 | 0,99 → 1,029; 1,005 |
| T 150×150×15×10 | central desde el ala grande, en el lado del alma | 0,63 → 1,133; 1,021 | 0,80 → 1,063; 1,012 | 0,87 → 1,044; 1,009 | 0,92 → 1,036; 1,008 |

El mayor de todos los casos, también con carga repartida, axil y los dos juntos. Ninguno baja de 1:

| Perfil | Antes, 2 partes | 2 partes | 4 | 8 |
| --- | --- | --- | --- | --- |
| I 300×150×10,7×7,1 | 1,24 | 1,019 | 1,003 | 1,0002 |
| I 600×220×19×12 | 1,22 | 1,019 | 1,002 | 1,0002 |
| H 200×200×15×9 | 1,25 | 1,026 | 1,003 | 1,0002 |
| U 300×100×16×10 | 1,29 | 1,029 | 1,004 | 1,0002 |
| I de 350 con alas de 200 y 100 | 2,26 | 1,094 | 1,008 | 1,0006 |
| T 150×150×15×10 | 2,10 | 1,133 | 1,021 | 1,0072 |

- La meta era 5 % con 2 partes y 1 % con 4. No se alcanza con 2 partes en la I de alas desiguales, hasta 1,094, ni en la T, hasta 1,133; ni con 4 en la T de 3 y 6 m, hasta 1,021. Es donde más pesa `βy θ′²`; no se ha comprobado que sea la causa. Todos los errores son por exceso, del lado inseguro: `API-W-LATERAL-PARTS` avisa con un solo eje de simetría y menos de 8 partes, y con cualquier perfil y una parte.
- Angular 200×100×12 en sus ejes, I, U e I de alas desiguales con flexión en los dos ejes, axil y carga excéntrica en las dos direcciones, y voladizos con carga en la punta: hasta 1,094 con 2 partes, 1,023 con 4 y 1,004 con 8.
- Fórmulas cerradas, que no usan `ThinBar`: `π/L·√(EIy(GJ + π²EIw/L²))`; con asimetría, `M² − β n M = n(GJ + π²EIw/L²)` con `n = π²EIy/L²`, los dos signos; y torsión pura, `(GJ + π²EIw/L²)·A/(Iy + Iz)`. Con 2 partes, menos del 5 % y del 2 %; con 4, menos del 1 % y del 0,2 %. En `crates/engine-elements-frame3d/tests/thin_walled.rs`.
- El camino entero, `stagedConstruction` por `Structure` con la I de alas desiguales y 4 partes: aguanta el 97 % de la carga de `ThinBar` y falla con el 103 % con `ENG-E-0006`, con flexión uniforme y carga central arriba, en el centro y abajo, los dos signos. En `crates/engine-api/tests/thin_walled.rs`.
- Las estaciones equilibran los extremos y un giro rígido solo gira las fuerzas, con y sin liberaciones y partes: `tests/lateral.rs`, errores relativos menores de 1e-10 y 1e-12.
- El 4,9 que daban unas notas para una T no se ha vuelto a encontrar: el elemento anterior da como mucho 1,63 con flexión uniforme y 2,10 con carga central y dos partes.

**Coste.** En release, un marco de 525 nudos y 1.302 barras en I con viento y carga repartida, en una etapa, sin los datos y con `profile` y `load_point`: 0,7 y 2,1 s con `second_order` y dos partes; 1,5 y 4,4 s con cuatro; 0,23 y 0,25 s sin segundo orden. Sin los datos, ese marco y los 81 modelos de `fixtures/input/valid` dan los mismos bytes que antes de este cambio.
