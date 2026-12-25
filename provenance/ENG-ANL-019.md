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
- **Iteración.** Cada corrección resuelve el residuo de las fuerzas totales con el factor de `Σ r K₀ + Kg`. El factor se renueva si `Kg` cambia más del 1 % o si la convergencia es lenta. Acaba con una corrección en energía de 1e-13, o la que permita el redondeo, y el equilibrio se comprueba después con el mismo criterio que sin segundo orden. La fuerza de los tendones entra en la misma iteración.
- **Estabilidad.** La inercia de `Σ r K₀ + Kg` al final de cada paso no puede tener valores negativos. Si los tiene, el error `ENG-E-0006` dice la etapa o la combinación, y el instante o los dos tiempos entre los que ocurre.
- **Esfuerzos.** `geometric_recover` añade a las estaciones los momentos de `N` sobre la deformada, y se buscan los puntos donde gira el diagrama. El cambio de una etapa es el estado de ahora menos el de antes, también en esa parte.
- **Equilibrio global.** Los momentos se toman sobre la estructura desplazada: se suma el de `Kg d`.
- **Combinaciones.** La superposición no vale. Con los dos factores 1, las cargas actúan sobre el estado de la etapa. Con otros, se repite la obra desde el principio con cargas, asientos y retracción por `factor` y con las fuerzas que tuvieron los tendones, paso a paso, por `prestress_factor`; después actúan las cargas de la combinación, y los tendones siguen su deformación. Cuando las fuerzas son pequeñas da la superposición.
- **Diseño.** `concrete_members::bends_once` acepta la esbeltez del diseño con las etapas sin segundo orden y la rechaza con él. Con tendones pide combinaciones con `primary` = false: el axil de la pieza sin el tendón contaría como carga exterior.

| Caso | Referencia | Error |
| --- | --- | --- |
| Edificio con láminas, diafragmas, cercha y temperaturas, en una etapa | `pDeltaCombinations`, con la deriva un 12 % mayor que la lineal | menos de 1e-9 m y 0,1 N |
| Voladizo con carga lateral y axil del 60 % del crítico, y con tracción del 90 % | Ecuación de la viga-columna, ocho partes | 2e-6 |
| Columna construida sobre otra ya desplazada, en las dos posiciones | Integración propia de Runge y Kutta de las dos ecuaciones | 3e-7 |
| Pórtico asimétrico al que se quita un puntal | Momentos en la posición desplazada | 7e-6 |
| Columna con tendón recto de tres veces su carga crítica, con y sin adherencia, sola y con carga exterior | La misma columna sin tendón | 1e-9 |
| Tendón excéntrico de dos veces la carga crítica, a los dos lados | `T e L²/(2EI)` | 2e-9 |
| Banda de láminas con ese tendón | La misma sin tendón | 0,3 % sola y 1 % con carga exterior |
| Combinaciones con factores 1 y 1,4 | La obra calculada con esas cargas | 5e-14 |
| Combinaciones con tendón y fuerzas pequeñas | Superposición | 2e-12 |

Coste añadido, en release y en la misma máquina, sin y con la opción: un marco con 525 nudos y 1.300 barras, de 3,7 a 19,3 s; vigas con tendones, de 0,46 a 1,8 s. Incluye pasar de una a dos partes por barra. Sin la opción el tiempo no cambia.

Dentro de la prueba, la carga exterior que hace pandear la columna está entre el 99 y el 101 % de la crítica, con el tendón o sin él, y la misma fuerza aplicada desde fuera la hace pandear.

## 9. Límites

- Giros pequeños. Los ejes de los elementos no giran, y `Kg` no lleva el acoplamiento de flexión y torsión: el pandeo lateral de una viga no sale de aquí.
- El segundo orden entre los nudos de una barra depende de `member_parts`: 2 por defecto con esta opción.
- Los muelles no aportan `Kg`.
- Elementos lineales. Las barras de fibras, los muelles no lineales y los lechos que solo comprimen se rechazan. Sumarles las etapas exige un Newton con piezas que nacen a mitad de la historia.
- Una pieza retirada no vuelve con el mismo identificador.
