# Bitácora de sala limpia · ENG-LOAD-006

- Ticket / PR: MAM-1055, fuerza lateral equivalente, rigidez de piso y cortante mínimo del espectro. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `engine-input/1` gana `cases[].seismic_load` y `minimum_base_shear` en cada dirección del espectro. `results/1` gana `seismic_loads`, `lateral` en los pisos de un caso y `scale` en una envolvente. Todos opcionales.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo, norma ni página externa. El reparto `W hᵏ` es de uso común; ningún coeficiente, exponente, excentricidad ni límite está en el código: los pone el usuario.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/seismic.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Quién hace qué

- `engine_loads::seismic` reparte la fuerza. Es una función de pesos, alturas y opciones, sin modelo ni casos.
- `run/seismic.rs`, en `engine-api`, saca los pesos de los casos y convierte el resultado en cargas de nudo antes de elegir el método. Los métodos no saben que existe, así que un caso sísmico sirve en combinaciones, P-Delta y los demás.
- `Stories::stiffness` lee la rigidez de los resultados de un caso.

## 2. Peso

El peso de un nudo es la suma, por casos y factores, de su fuerza vertical hacia abajo: cargas de nudo y fuerzas equivalentes de barras y láminas, con su peso propio. Se suma antes de mirar el signo: un nudo puede tener un tirón en un caso si otro lo compensa. Un neto hacia arriba es un error.

Cuenta el peso por encima de la base. El de un nudo que no está en ningún piso es un error, para que no se pierda. Dos pisos solapados también lo son.

## 3. Reparto en altura

`F_i = V W_i h_iᵏ / Σ_j W_j h_jᵏ`, con `h` del nivel superior del piso a la base. `V` se da, o es un coeficiente por el peso. Se usa `h/h_máx` para que la potencia no desborde.

## 4. Reparto en planta y torsión

Una aceleración horizontal igual en todo el piso da a cada nudo `F_i w/W_i`. Su resultante pasa por el centro de los pesos.

La torsión es `T_i = F_i e b_i`, con `b_i` el ancho de los nudos del nivel superior perpendicular a la dirección, y positiva según +Z. Se aplica como una aceleración de giro alrededor de ese centro: con `r` desde el centro e `I = Σ w r²`,

`f = T (w/I) (−r_y, r_x)`.

Como `Σ w r = 0`, la fuerza total es nula, y `Σ r × f = T`. No hace falta diafragma. Si todo el peso está en una vertical, `I = 0` y la torsión entra como momento en sus nudos, que deben tener el giro Rz.

Con un diafragma rígido solo cuentan la fuerza y el momento totales, y da igual cómo se repartan.

### Amplificación

Se resuelve el caso con la torsión sin amplificar y sin asentamientos. En el nivel superior de cada piso, `r_i` es el mayor desplazamiento según la dirección entre la media del mayor y el menor, y

`A_i = min(máximo, max(1, (r_i/límite)²))`, `T_i ← A_i T_i`.

No se itera: `r_i` es siempre el de la torsión original. El límite y el máximo los da el usuario. La carga queda amplificada antes de elegir el método, así que todos reciben la misma. Cuesta una factorización más, y solo si se pide. Con resortes no lineales no hay una rigidez con la que calcular `r_i`, y se rechaza.

## 5. Rigidez de piso

En un caso solo sísmico, `K_i = V_i / Δ_i`, según la dirección de la carga. `V_i` es la fuerza que cruza el piso justo debajo de su nivel superior. `Δ_i` es la media de los desplazamientos relativos mayor y menor de sus líneas verticales; en un piso rígido es el del centro de la planta.

Se dan los cocientes con el piso de encima y con la media de los tres de encima, y el de la deriva mayor con esa media. Los límites que definen un piso blando o una planta irregular son de cada norma. El caso no admite otras cargas porque contaminarían `Δ_i`.

`K_i` depende del reparto de fuerzas y del resto del edificio. No es la suma de rigideces de sus columnas, salvo que sus nudos no giren.

## 6. Cortante mínimo del espectro

El problema es lineal en el espectro. Si el cortante basal `V_d` de una dirección no llega al mínimo, su espectro y su aceleración residual se multiplican por `V_mín/V_d`, antes de recuperar nada. Crecen en esa proporción todas sus respuestas, también las derivas, y las reglas entre direcciones usan ya el espectro escalado. En `cqc3` el factor va con el espectro y no con el eje. Nunca reduce.

## 7. Límites

- La torsión accidental del espectro está en `ENG-ANL-012`, §8.
- `lateral` sale en `linearStatic`, no en P-Delta.

## 8. Comprobaciones

- Dos pisos con carga viva descentrada, tres direcciones y excentricidades de ambos signos, con y sin diafragma: pesos, centros, fuerzas y torsiones a mano, y las seis reacciones en equilibrio.
- Torre de cinco pisos sin giros: rigideces `12 E I/h³` y sus cocientes.
- Planta con un lado tres veces más rígido: desplazamiento y giro de un sistema de dos ecuaciones a mano.
- Esa misma planta con amplificación: el factor, la torsión y las derivas a mano, con el límite activo, con el máximo activo y sin llegar al límite.
- Un pórtico de fibras empujado con esta carga: cada piso lleva su parte de la fuerza de la curva.
- El caso sísmico da las mismas fuerzas de barra que sus cargas escritas en los nudos, en una combinación y en P-Delta.
- Sótano: sin fuerza, pero con todo el cortante.
- Espectro con mínimo: todos los valores crecen lo mismo, con `srss`, `percentage` y `cqc3`.
