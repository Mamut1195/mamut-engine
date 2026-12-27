# Bitácora de sala limpia · ENG-GEO-016

- Ticket / PR: MAM-1055, método `retainingWalls`: muros de contención con su terreno y su hormigón. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `Passive`, `Cover`, `Wall::slab_key_moment`, `Wall::stem_thickness` y `Distribution::with_resultant` en `engine-geo`; método experimental `retainingWalls` en `engine-input/1` y `results/1`, con TOML y Python.
- Fuentes permitidas usadas: ninguna nueva. El ejemplo publicado es el apéndice A de ADA408335, citado en [ENG-GEO-014](ENG-GEO-014.md).
- Derivaciones propias: las de las secciones 2 a 5.
- Código de terceros copiado: ninguno. No se añade ninguna crate.
- Validación: a mano, por integración independiente y con el ejemplo publicado, en `crates/engine-api/tests/retaining_walls.rs` y `crates/engine-geo/tests/retaining.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Comprobar un muro en voladizo por metro, sin estructura: estabilidad de cada caso y secciones de alzado, puntera, talón y llave. Las acciones, sus signos y los empujes son los de [ENG-GEO-014](ENG-GEO-014.md).

## 2. Casos

Cada acción `i` llega a la base como `(Vᵢ, Mᵢ, Hᵢ)`, sin mayorar. El caso da un factor a cada una y se suman. El factor va antes de buscar la presión de contacto, porque con contacto parcial la presión no es lineal en las cargas.

Un factor que falta para una acción presente es un error. Así ninguna se pierde en silencio.

El sismo añade al empuje `(K_AE·(1 − kv) − K)` por capa. Su fuerza sale de las capas y se reparte en línea recta con la resultante a la altura pedida, `a·h`. La línea que da la fuerza `F` y ese brazo es

```text
p(arriba) = 2F/h·(3a − 1),   p(abajo) = 2F/h·(2 − 3a)
```

Entre `a = 1/3` y `a = 2/3` no cambia de signo; fuera de ahí se rechaza.

## 3. Terreno delante

La presión pasiva a la profundidad `z` es la del terreno de delante, `Kp·σ'v + 2c√Kp`, sin lo que añade la base al terreno que pisa: queda del lado seguro. Con fuerza inclinada solo cuenta su parte horizontal.

- Deslizamiento: resiste desde la profundidad que se ignora hasta el fondo de la llave, por el factor que da quien llama. Solo si el empuje va hacia la puntera.
- Llave: en una sección a `s` bajo la base actúa `V = ∫p dz` y `M = ∫p·(z − z_s) dz` de ahí al fondo. Se obtienen de la fuerza y el momento acumulados de la presión, que son exactos. Estira la cara de la puntera.
- Base: el momento de la llave en su raíz vuelca el muro hacia la puntera, y pasa a la puntera o al talón si la llave cuelga de ellos. Con la llave a ambos lados de la sección cuenta entera donde tiene su centro.

El momento de la presión pasiva sobre el canto de la base ayuda al muro. No se cuenta.

El agua de delante empuja hacia el terreno con su presión hidrostática, y se suma con el mismo factor que la de detrás. El peso del suelo de la puntera sale de sus capas, con el saturado bajo el agua.

## 4. Capacidad portante

La base es una franja: `L` tiende a infinito. Las fórmulas necesitan un valor finito y se toma `L = 10⁹ m`, con las cargas multiplicadas por `L`, así que los factores de forma quedan en su límite con un error relativo del orden de 10⁻⁹. Terzaghi se rechaza, porque no cubre carga inclinada.

Hansen y Vesic no tienen valor cuando la fuerza horizontal pasa de `N·tan φ + B'·c_a`. El caso va entonces a `unstable`, como en `foundations`.

## 5. Secciones

Por metro, con la compresión negativa como en `concreteSections`:

- Alzado: `N = −ΣγᵢNᵢ` y `M` en el centro del canto a esa altura. Cualquier altura vale, para poder cortar barras.
- Puntera, talón y llave: sin axil.

`utilization` hace crecer a la vez momento, axil y tracción del cortante, y toma el peor caso de cada cara. `resisted` es el momento con ese axil y esa tracción.

La tracción de las bielas es `V_s·cot θ`, de `engine_design::shear`. En la cara de un apoyo las bielas se abren en abanico y las barras solo ven el momento de la cara; a la distancia pedida ven su momento y la tracción. En una sección del alzado sobre el pie no hay apoyo: allí el cortante y su tracción se toman en la propia sección, y se rechaza una distancia.

### Pasivo escrito por quien llama (MAM-1055)

`front.passive` toma ya coeficientes escritos, uno por capa. Se añaden dos datos que no pasan por
ninguna teoría:

- `front.passive.pressures`: presiones horizontales por tramos rectos de profundidad desde la
  superficie de delante, con la forma de `sheetWalls`. Se integran como las calculadas, con el mismo
  `ignored_depth` y `factor`, y también doblan la llave. No hay presión fuera de los tramos, y con
  sismo valen lo mismo.
- `walls[].passive`: la fuerza por metro. Se suma a lo que resiste la base si el muro va hacia la
  puntera, y el factor de `resistance_factors.sliding` multiplica la suma. Una fuerza sin su altura
  no da momento: no dobla la llave ni ayuda contra el vuelco, y `concrete.key` sigue pidiendo
  `front.passive`.

## 6. Comprobaciones

| Prueba | Referencia | Tolerancia relativa |
| --- | --- | --- |
| Contacto total, momentos y cortantes de alzado, puntera y talón | a mano e integrales | 1e-7 |
| Contacto parcial, triángulo de presiones | a mano | 1e-6 |
| Cada acción con su factor: diez acciones, fuerzas y momento | a mano | 1e-8 |
| Agua delante | a mano | 1e-9 |
| Trasdós inclinado, Coulomb con talud, dos alturas | integral sobre la cara | 1e-7 |
| Barras cortadas: gobierna 1,5 m sobre el pie | `concreteSections` con las mismas fuerzas | 1e-8 |
| Pasivo en base y llave, y su momento en la base y la puntera | integrales | 1e-7 |
| Mononobe-Okabe activo | fórmula escrita aparte | 1e-8 |
| Meyerhof y Vesic de una franja | fórmulas escritas aparte | 1e-8 |
| ADA408335, apéndice A | informe publicado | 1,5e-3, su redondeo |
| Pasivo escrito: fuerza, presiones por tramos y coeficiente | trapecio a mano, y las dos formas entre sí | 1e-9 |

## 7. Límites

Resueltos aquí, de los de [ENG-GEO-014](ENG-GEO-014.md) §7: presión pasiva delante de la base y de la llave, flexión y cortante de la llave, agua delante y suelo por capas sobre la puntera.

Quedan:

- Rozamiento de la base y presiones en su canto: su reparto no se conoce, así que no se cuenta su efecto en la flexión de puntera y talón.
- La llave supone que el muro se mueve con el terreno que hay entre la puntera y ella. No se busca otra superficie de deslizamiento, ni la estabilidad global del talud.
- Movimiento necesario para el pasivo: no se calcula. Lo que cuenta lo dice el `factor` de quien llama.
- Asientos y giro del muro: no se dan.
- Empujes de compactación, cargas en línea o en franja, reposo con talud y suelo más alto que el alzado siguen fuera del método. Las cargas en línea y franja existen en `earth_pressure`, solo en Rust.
- Superficies curvas de rotura en el pasivo: no se ha verificado una fórmula. Se avisa con `API-W-PASSIVE-FRICTION` y se admite el coeficiente de quien llama.
- Terreno horizontal delante, y agua que no pasa de la superficie en ninguno de los dos lados.
- `kv` cambia solo el empuje; los pesos los cambian los factores del caso.
- Muros con contrafuertes, con tirantes, de gravedad y de sótano: en [ENG-GEO-021](ENG-GEO-021.md).
