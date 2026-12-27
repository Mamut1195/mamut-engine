# Bitácora de sala limpia · ENG-CNX-004

- Ticket / PR: MAM-1055, límites de las uniones de acero. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: los campos nuevos de `connections` en `engine-input/1` y en `results/1`, y lo que piden a `engine-connections`. Sigue a ENG-CNX-003.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

Ninguna norma se nombra en el motor. Sus coeficientes son datos obligatorios de la entrada.

## 1. Una pieza da sus fuerzas a otras

El mecanismo es el que ya tenían los `groups`: la fuerza pasa a ser una acción más de quien la recibe, su fila dice de qué `piece` viene, y lo que gobierna allí cuenta también para quien la envía. `sends` lo abre a las demás listas. Las fuerzas se reparten al leer las opciones, antes de validarlas, así que las comprobaciones, el límite de memoria y el cálculo no distinguen una acción enviada de una escrita.

Primero dan las rótulas y después los empalmes. Un empalme no envía a otro, así que no hay ciclos. La traducción de axil, cortante y momento a la acción de cada lista es la misma función que usa `connection_design` con las fuerzas de una barra; lo que una lista no toma sale en `left_out`.

En el lado donde la gravedad va contra el sismo, `V = 2M/(L − 2s) − w(L − 2s)/2` levanta la viga y el momento tira del ala inferior: se envían con signo negativo.

`panels` necesita los dos momentos a la vez, y una acción enviada es una sola fuerza. Por eso nombra sus rótulas en `beams`, igual que `column_beams`, y suma sus momentos en la cara.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Rótula, empalme por alas, tirante, alma del pilar y grupo, en cadena | A mano | 10⁻⁹ |
| Once piezas de once listas que reciben tres fuerzas | El mismo documento con las fuerzas escritas a mano | Ninguna, ni en un bit |
| Zona de panel con dos rótulas | A mano | 10⁻⁹ |
| Empalme de una estructura con un tirante y una placa con su grupo | La fila de cada pieza | 10⁻⁹ |

Pruebas en `crates/engine-api/tests/connection_sends.rs`.

## 2. Empalme con las seis fuerzas

Con x a lo largo de la barra, y hacia arriba y z = x × y, el alma es delgada y sus tornillos la dejan girar fuera de su plano, así que no toma cortante lateral, momento alrededor del alma ni torsión. Quedan dos cortantes de ala y dos ecuaciones de equilibrio en el centro de gravedad, sin ninguna hipótesis más:

```text
V_s + V_i = V_z                 V_s = (T − V_z y_i)/(y_s − y_i)
V_s y_s + V_i y_i = T           V_i = (V_z y_s − T)/(y_s − y_i)
```

Con alas iguales es la mitad del cortante en cada una y la torsión como un par. Repartir el cortante por inercias y pasar la torsión al centro de cortante da lo mismo. El momento alrededor del alma se reparte por `t b³/12`, porque las dos alas tienen la misma curvatura.

Cada ala queda con axil, cortante y momento en su plano. Su `group` y su `section` son los que ya había, por `sends`: no hay un cálculo aparte. Si los extremos se tocan, la presión de cada ala cuenta su peor borde. `flange_strengths` es solo axil, así que con `lateral` pide que las dos alas se envíen a quien compruebe lo demás.

La torsión de alabeo trae además un bimomento en la barra, que no está entre sus seis fuerzas; `lateral` no lo ve.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Seis fuerzas a la vez en un perfil de alas distintas, con pernos en alas y alma | Suma en el espacio de la fuerza y el momento de los 15 pernos | Menos de 10⁻⁴ N y N·m, con 200 kN y 70 kN·m |
| Reparto del momento lateral, placa de ala y contacto | A mano | 10⁻⁹ |
| Extremo de una barra de una estructura en el espacio | Equilibrio con sus fuerzas | Menos de 10⁻⁶ N y N·m |

Pruebas en `crates/engine-api/tests/connection_sends.rs`.

## 3. Tubos: momentos en las ramas, cordón circular y solape

### Momentos en las ramas

Es mecánica. Las líneas de rotura de la cara ya daban la resistencia a cada momento de un rectángulo solo. El dominio plástico es convexo, así que sumar los usos de la fuerza de las dos ramas y de cada momento es seguro. Los momentos se buscan sin limitar el mecanismo al hueco entre ramas: el mínimo es menor o igual, y queda del lado seguro. El punzonamiento y las paredes usan la teoría elástica sobre la línea que trabaja; para las paredes es su línea media. Los anchos eficaces son datos. De un momento fuera del plano, `M sen θ` flecta la cara y `M cos θ` gira la rama alrededor de la normal; lo segundo no se compara.

### Cordón circular

Una rama carga el cordón por sus dos lados. Una rebanada del cordón es un anillo cargado en su plano, equilibrado por el flujo de cortante de un tubo delgado, `V sen φ/πr` y `T/2πr²`. Cualquier estado `m(φ) + a + b cos φ + c sen φ` está en equilibrio. La resistencia es el menor máximo de ese momento, y es la de un mecanismo de cuatro rótulas de signo alterno: se busca cambiando una rótula cada vez, hasta que ninguna sección pasa de las cuatro. Estática y mecanismo coinciden, así que el valor es exacto para el anillo, salvo que la rótula caiga entre dos de los 1440 puntos.

Con dos ramas iguales y opuestas sale `N = 4 m_p L/(R(1 − d/D))`. El largo `L` de la rebanada no sale de esta mecánica: se ajusta a ensayos y es dato. El axil de la pared queda fuera. Dos ramas que ocupan la misma parte del contorno no pueden estar en la misma sección, como en un nudo en K; se rechazan, porque sus fuerzas se anularían en el anillo y el resultado sería inseguro.

Para nudos en K, momentos en el plano y ramas tan anchas como el cordón solo hay ajustes a ensayos. `fit` da la forma `c(1 + aβ^p)/(1 − bβ) γ^q g`, el efecto del hueco `g` y los exponentes que juntan las tres cargas, sin valores por defecto, salvo los exponentes: 1, la suma, que es la opción segura.

### Solape

El reparto entre las dos ramas, el corte a lo largo del cordón y la fuerza y el momento sobre la huella común son equilibrio. Cuánto trabaja cada pared (anchos eficaces, `full_sides`, `full_width`, `hidden`) son ajustes a ensayos que cambian de una norma a otra: datos obligatorios.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Anillo con dos ramas opuestas | Ocho rótulas, a mano | 8,7·10⁻⁶ |
| Anillo con una rama, con un momento, y con dos ramas a 90° | Búsqueda independiente entre todos los mecanismos de cuatro rótulas, con el trabajo del cortante integrado | 6,4·10⁻⁵ |
| Línea alrededor de una rama inclinada | Longitud de la elipse de Ramanujan | 5,3·10⁻¹³ |
| Solape del 50 % | Ejemplo de CIDECT DG3, página 59: 0,80 | 0,798 |
| Efecto del hueco | Tabla A2 de CIDECT DG1, con dos cifras | Dentro del redondeo |
| Momentos, punzonamiento, paredes, corte y ajustes por el motor | A mano | 10⁻⁹ |

Los coeficientes de los ejemplos publicados están solo en las pruebas. Pruebas en `crates/engine-connections/tests/round_tubes.rs` y `crates/engine-api/tests/connection_checks.rs`.

Fuentes, leídas en extractos de búsqueda y no enteras:

- ESDEP, lección 13.2, modelo del anillo: http://fgg-web.fgg.uni-lj.si/~/fsinur/ESDEP/master/wg13/l0200.htm
- Structural Hollow Sections: https://pd2.hk/new_docs/Structural%20Hollow%20Sections.pdf
- CIDECT, Design Guide 1, 2.ª edición: https://pdfcoffee.com/cidect-dg1-design-guide-for-circular-hollow-section-chs-joints-under-predominantly-static-loading-pdf-free.html
- CIDECT, Design Guide 3, 2.ª edición: https://res.cloudinary.com/engineering-com/image/upload/v1691093793/tips/CIDECT-Design_Guide_03_Ed02_mhxoam.pdf
- New Steel Construction, enero de 2012: https://www.newsteelconstruction.com/wp/wp-content/uploads/2012/03/TechJan12.pdf
- En la búsqueda salieron también extractos de ISO 14346.
