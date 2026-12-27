# Bitácora de sala limpia · ENG-CNX-003

- Ticket / PR: MAM-1055, las trece uniones de acero. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: los campos nuevos de `connections` en `engine-input/1` y en `results/1`, y lo que piden a `engine-connections`. Sigue a ENG-CNX-001 y ENG-CNX-002.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Consultado para saber qué pide la aplicación, sin copiar nada: `mamut-steel-connections`, solo los nombres de sus comprobaciones y su contrato de resultados.
- Revisor de sala limpia: PENDING.

Ninguna norma se nombra en el motor. Sus coeficientes son datos obligatorios de la entrada.

## 1. Todos los límites

`all_limits` hace que cada acción liste lo que ya se comparaba: demanda, resistencia, unidad y uso, que siempre es la demanda entre la resistencia. Un límite con varios efectos a la vez tiene unidad `1`, su demanda es la parte de la resistencia en uso y su resistencia es 1; detrás van sus partes, que no gobiernan solas. La fila de una unión por componentes puede agotar su resistencia antes que la unión, porque las demás siguen.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Los ejemplos de `connections` y `connection_design`, con y sin el campo | El mismo documento al quitar lo añadido | Ninguna |
| Dos tornillos con cortante y tracción, y una placa | Cuenta a mano de los cinco límites | 10⁻⁹ |
| El peor límite de cada comprobación en una estructura | Lo que gobierna y su combinación | 10⁻⁹ |

Pruebas en `crates/engine-api/tests/connection_limits.rs` y en `bindings/python/tests/test_structure.py`.

## 2. Fuerza concentrada

**Fluencia.** La fuerza se abre a los dos lados sobre una profundidad con una pendiente, que son datos, y nunca pasa del extremo de la barra. `end_zone` es la distancia hasta la que una norma no cuenta el lado del extremo.

**Arrugamiento.** No tiene teoría cerrada. Se programa la forma `c t² (1 + (a N/d + b)(t/t_f)^e) √(E f t_f/t)`, con c, a, b y e como datos.

**Pandeo.** Placa entre las alas, articulada en ellas, con dos fuerzas iguales en la línea x = 0. Con `w = f(x) sen(πy/h)` y `k = π/h`:

```text
D (f'''' − 2k² f'' + k⁴ f) = P k² f(0) δ(x)
extremo libre:  f'' = ν k² f,   f''' = (2 − ν) k² f'
```

Lejos del extremo sale `P = 4πD/h`; en el mismo extremo, `(1 − ν)(3 + ν) πD/2h`; entre medias, la solución que se anula lejos. Con una sola onda entre alas la carga es la menor, porque crece con el número de ondas.

**Ala.** El patrón es el de la placa de extremo, con la placa de continuidad como límite de las charnelas, el extremo libre de la columna y los grupos de filas separados. La primera versión solo buscaba un patrón con todas las filas y daba de más con filas a más de `2√(bg)`; lo encontró la prueba a mano. `end_plates` tiene esa limitación, que no importa con las separaciones usuales entre filas.

**Placas.** Toman `F − mín(resistencias)`, o la fuerza que mande el dato. En pandeo trabajan con una franja de alma.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Pandeo a seis distancias del extremo, con ν = 0 y 0,3 | Elementos finitos de la franja, en la prueba | 10⁻⁵ |
| Una fila en un ala larga | `16 mₚ √(b/g)`, a mano | 10⁻⁴ |
| Dos filas lejanas; dos filas con una placa a 40 mm | Suma de grupos, a mano | 10⁻³ y 10⁻⁴ |
| Extremo libre | Mecanismo a mano: la supera como mucho 10⁻⁶ | Cota |
| Longitudes, área e inercia de las placas, y cada límite por JSON | A mano | 10⁻⁹ |

Pruebas en `crates/engine-connections/tests/webs.rs` y `crates/engine-api/tests/connection_checks.rs`.

## 3. Placas y cartelas

**Sección neta.** El ancho neto es el menor de todas las líneas que cruzan la pieza por sus agujeros, con `s²/4g` de Cochrane en cada tramo inclinado. Se busca con programación dinámica, del borde hacia dentro. El retraso de cortante es `1 − x/l`, y en un tubo ranurado `x` sale del centro de media sección. Una sección se da en franjas horizontales y un agujero es una franja que resta: de ahí salen el área, la inercia, el módulo plástico y el área de cortante, que cuenta a cada altura hasta el espesor del alma.

**Pandeo.** La carga elástica la dan la teoría o un coeficiente de la entrada; la resistencia, `member_strength` de `engine-design` con la curva y los factores de la entrada. Una placa con un borde sujeto usa `PlateField`; sin ninguno, vuelca como un perfil rectangular con `π/L √(E I G J)`. En la sección de Whitmore, la longitud libre va hasta los bordes que sujetan la placa: la del centro, o la media de tres (Thornton). Si un extremo no tiene borde delante, no entra en la media.

**Ranuras.** El agujero es un rectángulo con dos medias circunferencias. La distancia libre va de su frente al borde o al agujero siguiente, en la dirección de la fuerza de cada tornillo.

**Bloque con soldaduras.** El extremo interior de cada cordón hace de agujero sin tamaño.

**Deslizamiento.** La tracción quita apriete: `V/(φ μ P n) + c T/P ≤ 1`.

**Contacto.** Las compresiones pasan de una pieza a otra y las placas toman la parte que diga el dato. Es un reparto en equilibrio con la sección elástica.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Tres agujeros al tresbolillo; placa con tres agujeros; una T; un perfil | A mano | 10⁻¹² |
| Placa cuadrada comprimida con cuatro bordes articulados | `k = 4` | 10⁻⁶ |
| Placa cuadrada con un borde libre | `k = 1,43` | 2 % |
| Longitudes libres de una cartela a 45° | A mano | 10⁻⁹ |
| Ranura del tamaño de su agujero, en tres direcciones | El agujero redondo | 10⁻⁹ |
| Bloque con ranuras y con dos cordones; deslizamiento; contacto | A mano | 10⁻¹² |
| Cada límite por JSON | A mano | 10⁻⁹ |

Pruebas en `crates/engine-connections/tests/net.rs` y `crates/engine-api/tests/connection_checks.rs`. `k = 4` y `k = 1,43` son conocimiento general.
