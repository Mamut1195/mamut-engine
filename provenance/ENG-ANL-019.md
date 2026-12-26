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
- El segundo orden entre los nudos de una barra depende de `member_parts`: 2 por defecto con esta opción. La carga de vuelco sale por exceso, del lado inseguro: 10 % con 2 partes, 2,7 % con 4 y 0,8 % con 8. Con una parte no se ve el vuelco entre los nudos.
- **Sin alabeo.** La barra solo tiene la torsión de Saint-Venant. En un perfil con dos ejes de simetría, el momento crítico uniforme sale `√(1 + π²E Iw/(G J L²))` veces menor que el real, del lado seguro. Medido con la barra con alabeo de `engine-design` (`ThinBar`), motor entre real:

  | Perfil | Carga | L = 3 m | 6 m | 9 m | 12 m |
  | --- | --- | --- | --- | --- | --- |
  | I 300×150×10,7×7,1 | uniforme | 0,55 | 0,79 | 0,89 | 0,93 |
  | I 600×220×19×12 | uniforme | 0,37 | 0,63 | 0,77 | 0,85 |
  | H 200×200×15×9 | uniforme | 0,70 | 0,89 | 0,95 | 0,97 |
  | U 300×100×16×10 | uniforme | 0,77 | 0,93 | 0,97 | 0,98 |
  | I 300×150 | central, 0,15 m sobre el eje | 0,87 | **1,12** | **1,15** | **1,15** |
  | H 200×200 | central, 0,15 m sobre el eje | **1,28** | **1,33** | **1,27** | **1,22** |
  | I de 350 con alas de 200 y 100, la pequeña comprimida | uniforme | **1,67** | **1,60** | **1,45** | **1,35** |
  | La misma, la grande comprimida | uniforme | 0,30 | 0,50 | 0,62 | 0,70 |
  | T 150×150, el alma comprimida | uniforme | **1,63** | **1,29** | **1,18** | **1,14** |

  Quedan del lado inseguro, en negrita, la carga por encima del eje si se da en el eje, y los perfiles con un solo eje de simetría que comprimen el lado pequeño. Lo primero se corrige con un poste rígido o brazos rígidos que pongan la carga en su altura; lo segundo no: hay que comprobarlo con `steel_design`. En secciones macizas y cerradas el alabeo no cuenta. Un cálculo que da `ENG-E-0006` con un perfil abierto puede estar bien arriostrado: se puede dar `J + π²E Iw/(G L²)`, exacto con flexión uniforme entre horquillas separadas `L`.
- El giro por axil solo, `N(Iy + Iz)/A·θ′²`, no está: no se ve el pandeo por torsión pura de cruces y angulares delgados, cuya carga sin alabeo es `G J A/(Iy + Iz)`. Con perfiles en I, ese término sin el alabeo rechazaría columnas válidas.
- Las láminas y los muelles de giro no tienen términos de sus momentos.
- Si la inercia débil no es pequeña frente a la fuerte, la iteración puede parar con `ENG-E-0007` un poco antes de la carga de vuelco. En un voladizo con una relación de 0,3 converge al 80 % y no al 90 %, cuando ya baja una quinta parte de su luz.
- Elementos lineales. Las barras de fibras, los muelles no lineales y los lechos que solo comprimen se rechazan. Sumarles las etapas exige un Newton con piezas que nacen a mitad de la historia.
- Una pieza retirada no vuelve con el mismo identificador.
