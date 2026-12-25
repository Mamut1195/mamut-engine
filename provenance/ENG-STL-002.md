# Bitácora de sala limpia · ENG-STL-002

- Ticket / PR: MAM-1055, velocidad de `steel_design`. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: el mismo de ENG-STL-001. No cambia la entrada ni la forma de los resultados.
- Fuentes permitidas usadas: ninguna nueva. La ley de inercia de Sylvester es conocimiento general, y ya la usaba `pencil.rs`.
- Derivaciones propias: las de las secciones 2 y 3.
- Código de terceros copiado: ninguno.
- Validación: comparación byte a byte con el motor anterior, `crates/engine-design/tests/steel_buckling.rs` y `crates/engine-api/tests/steel_design.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Qué costaba

Edificio de 5 × 6 pilares y 8 pisos, 632 barras, 20 combinaciones, vigas con apoyos reales. Con callgrind, el diseño era el 84 % de las instrucciones: 70 % en el pandeo lateral de cada barra con cada combinación, un 12 % en la superficie plástica y el resto en propiedades y tablas. Dentro del pandeo, dos tercios eran factorizaciones de `K − λS`.

## 2. Qué cambia sin cambiar ninguna cifra

- `Pencil::factor` elimina por columnas. Cada elemento recibe las mismas restas en el mismo orden, así que sale el mismo número; el bucle interior es contiguo. Para saber si un factor queda por debajo de la prueba basta el primer pivote negativo.
- La matriz de cada parte suma solo los 16 productos que no son cero, y no los 144.
- Con momento solo en el eje fuerte y sin axil, `u` no se une a `v` ni al giro, y no pandea. Se comprueba aparte que esté sujeto y se resuelven cuatro incógnitas por nudo en vez de seis.
- `compare_beyond` recibe el uso de la sección en la peor combinación anterior. La suma de las razones de cada fuerza es una cota superior: si no lo pasa, no hace falta la superficie plástica.
- La superficie plástica guarda la fuerza de cada placa entera, que solo depende del perfil, y no recorta las placas que quedan enteras a un lado del eje neutro. Son las mismas sumas en el mismo orden.

## 3. Cargas que no pueden mandar

El uso por flexión fuerte y por interacción no crece cuando crece el momento crítico, si la curva no sube con la esbeltez (`Curve::falls` lo comprueba; si sube, todo se resuelve como antes). Entonces, para cada combinación después de la primera:

1. se busca un momento crítico `M` con el que la combinación no pasa del peor uso conocido, bajando desde el de la combinación que manda;
2. con una factorización se comprueba que la barra no pandea con `M`. Si no pandea, su momento crítico es mayor, su uso es menor y no manda.

Solo las demás se resuelven del todo.

## 4. Un error encontrado

Dos puntos de un diagrama casi juntos, como una estación crítica al lado de una normal, dejaban una parte cortísima. Su rigidez crece con `1/h³` y tapaba a las demás, y el motor decía "The supports leave the bar loose" de una barra bien sujeta. Pasaba en el mismo edificio con tres perfiles por grupo (barra 586, combinación c11). Ahora un punto a menos de `L/10 000` de otro no lleva nudo, y su carga puntual va al más cercano.

## 5. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Edificio con longitudes de pandeo | Motor anterior | Ninguna, byte a byte |
| Edificio con apoyos | Motor anterior | Ninguna antes de quitar los puntos casi juntos; después, 134 valores de 11 barras cambian como mucho 2,3·10⁻¹¹ de sí mismos, salvo el empate de la barra 474 |
| Seis combinaciones a la vez | Cada una sola | Ninguna |
| `stands` | `buckling`, al 0,999 y 1,001 de su factor, con movimientos unidos y separados | Coinciden |
| Puntos a 10⁻³ … 10⁻⁷ m de otro, con la carga alta | Diagrama sin ellos | 2·10⁻⁴ o menos |

El empate: en la barra 474, `c3` y `c4` son el mismo viento en sentidos contrarios y dan el mismo uso en extremos opuestos. Al moverse ese uso en 10⁻¹², la causa que se nombra pasa de `c4` a `c3`, con su posición y el signo de su fuerza. Las dos respuestas son correctas.

## 6. Tiempos

Tiempo de CPU de todo el programa, en segundos, en la misma máquina y con otros trabajos en ella. El modelo y sus 20 combinaciones son propios: los 21,6 s del encargo no se han reproducido.

| Caso | Antes | Después |
| --- | --- | --- |
| Sin diseño | 2,25 | 2,2–2,4 |
| Con longitudes de pandeo | 2,94 | 2,3–2,6 |
| Vigas con apoyos | 7,7–8,2 | 3,5–3,7 |
| Todo con apoyos y tres perfiles | Falla (sección 4) | 3,4–3,9 |

El diseño de las vigas con apoyos pasa de unos 5,7 s a unos 1,3 s, menos que los 2,2 s de la misma ejecución sin él. Esos 2,2 s incluyen leer la entrada y escribir los resultados: resolver y combinar es solo una parte.

## 7. Límites

- Con un espectro no hay diagrama y se resuelve el momento uniforme en los dos sentidos, como antes.
- `steel/pencil.rs` sigue: `engine-design` no depende de `engine-linalg`.
