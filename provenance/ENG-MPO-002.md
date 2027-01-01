# Bitácora de sala limpia · ENG-MPO-002

- Ticket / PR: MAM-1055, mampostería con las fuerzas del análisis. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `masonry_design` en `engine-input/1` y en `results/1`, y `engine_design::masonry::demand`. Los modos, las diagonales y el muro que se dobla son los de ENG-MPO-001, sin cambios.
- Fuentes permitidas usadas: en las secciones 1 a 5, ninguna; es estática. En la 6, las que cita, solo para comparar.
- Derivaciones propias: las de las secciones 1 a 3, 6 y 7.
- Código de terceros copiado: ninguno.
- Validación: `crates/engine-design/tests/masonry_demand.rs` y `crates/engine-api/tests/masonry_design.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Una sección en su plano

Una sección con axil `N`, cortante `V` y momento `M` es la base de un machón de altura `a = |M/V|` sin nada en su cabeza. Los modos de ENG-MPO-001 dan el cortante que resiste ese machón. Deslizamiento y diagonal se comparan con `V`. Aplastamiento y vuelco son momentos, `N (L − N/(f t))/2` y `N L/2`, que no dependen de `a`: se comparan con `M`, así que una sección con momento y sin cortante también se comprueba.

El axil solo se compara con `f L t` y el factor del aplastamiento. Una tracción sin barras no la resiste nada.

## 2. Fuera de su plano

La banda entre forjados lleva en sus extremos los momentos del análisis, `m₀` y `m₁`, y la presión uniforme que equilibra sus cortantes. De `m'' = −p`,

```text
p = −(m'(h) − m'(0)) / (h L),   m' = Vz en My,  −Vy en Mz
```

La compresión es la media de los dos extremos, que lleva la mitad del peso. La forma doblada la resuelve `slender::Strip`, con la rigidez que pierde al abrirse. Con carga que no es uniforme, `p` conserva el cortante total, no el momento de en medio.

## 3. Espectro

En un sitio, cada axil va con sus dos momentos y con el mayor cortante de los dos extremos. En los dos extremos de un muro no se conoce qué estados coinciden, y se prueban todas las parejas. Las dos cosas quedan del lado seguro.

## 4. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Voladizo de una barra | Peso, cortante, bloque comprimido y vuelco a mano | 10⁻⁹ |
| Cinco muros, de barra, banda y grupo, uno con castillos y un dintel con tirante, en tres combinaciones con viento en los dos sentidos | `piers` de `masonry` con las fuerzas copiadas de los resultados, estación a estación | 10⁻⁹ |
| Los dos machones de un muro de láminas con un hueco | Cortante, peso y vuelco de todas las cargas de encima | 10⁻⁹; el vuelco, 10⁻⁶ |
| Muro entre forjados con momento arriba y viento | `slender_walls` de `masonry` con la excentricidad y la presión a mano | 10⁻⁶; misma combinación |
| Diagonales de un relleno | `infills` de `masonry` y el axil de cada barra | 10⁻⁹ |
| Espectro con dos direcciones | Recorrido aparte de todas las ternas de los dos extremos | 10⁻⁹ |

## 5. Límites

- La sección es rectangular, con el eje de la barra o de la banda en el centro de su longitud. Los muros en T o en L se dividen.
- No se comparan juntos el plano y fuera del plano.
- La rigidez del modelo no cambia al agrietarse; las diagonales de un análisis lineal también tiran, y `tension` lo dice.
- `out_of_plane` parte de fuerzas de primer orden.

## 6. Castillos y dalas de un muro agrietado

Amp, subagente · 2027-01-01. `confinement` y `origin` en los muros de `masonry_design`, y `engine_design::masonry::confinement`.

**Cuándo.** La mampostería se agrieta si `|V|` llega al cortante diagonal sin ayuda ni factor de ENG-MPO-001, en algún corte y caso. Si algo tira del muro entero, sus juntas se abren aunque no llegue. Las grietas no se cierran: entonces todos los casos pedidos se calculan agrietados, piso a piso.

**Celosía.** Entre ejes de castillos extremos hay `B`; entre dalas, `h`; los paneles miden `bᵢ`. Cada panel es un puntal de esquina a esquina. Hipótesis:

1. El cortante entra repartido a lo largo del muro, `q = V/B`: cada puntal lleva `Vᵢ = q bᵢ`. Su parte vertical es `Vᵢ h/bᵢ = q h`, igual en todos, y su compresión `Vᵢ √(bᵢ² + h²)/bᵢ`.
2. El axil `N` se reparte por longitud de muro junto a cada castillo, `aᵢ/B`. El par lo toman los dos extremos.
3. Los castillos y las dalas solo llevan axil y el empuje en sus extremos: la albañilería los mantiene rectos.

Un corte a altura `s h` cruza los castillos y los puntales. Con tracción positiva, `M` positivo si tira del final e `yₘ` el centro entre castillos extremos, el equilibrio da

```text
Tᵢ = N aᵢ/B ∓ (M − N yₘ)/B [extremos] + |q| h · (s si arriba empieza un puntal + (1 − s) si abajo acaba uno)
```

Sin carga entre dalas, `Tᵢ` no cambia con `s`. En el extremo del que sale el puntal es la del momento de la base: el corrimiento de la tracción. En uno interior es `N aᵢ/B + |q| h`.

**Compresión.** El puntal tiene ancho, y parte de él puede caer sobre el castillo y no a su lado. Se da la del extremo donde llega, con toda su parte vertical, `|q| h − Tᵢ`. En el pie comprimido es `M/B` más su parte de `N`, con el momento de la base. Es una cota superior.

**Empujes.** La componente horizontal `Vᵢ` tira de la dala de arriba y de la de abajo; en cada panel se equilibra sola, así que una dala entre dos pisos toma la mayor y no la suma. El puntal empuja el extremo del castillo con `Vᵢ` y la dala con `q h`. Cómo se reparte entre los dos depende del contacto: `push_on_ties` lo dice, y sin él cada uno recibe todo.

**Espectro.** Cada fila de axil y momento, con el mayor cortante de los dos extremos en los dos sentidos.

**No sumar.** Se parte de las fuerzas del corte entero, que ya incluyen las de las barras de los castillos: el resultado las sustituye.

| Fuente | Qué se comparó |
| --- | --- |
| Brzev y Pérez-Gavilán (2014), *Seismic Design of Confined Masonry Buildings Using the Strut-and-Tie Method*, IIT Gandhinagar, <https://events.iitgn.ac.in/2014/masonry2014/handouts/Friday%20Feb%2021%20handouts.pdf> | Panel más bajo de un muro de cuatro pisos: castillo 21 359 kgf y puntal 20 278 kgf. |
| San Bartolomé (2006), *Ejemplo de aplicación de la norma E.070*, <http://blog.pucp.edu.pe/blog/wp-content/uploads/sites/82/2007/04/Ejm-Edificio-Alba-Confinada.pdf>, sección 9.2, muro X7 | `V h/L` del castillo interior, y `F = (M − V h/2)/L` de los extremos, 17,08 t. |
| San Bartolomé et al., *Diseño sísmico de edificaciones de albañilería confinada*, <http://blog.pucp.edu.pe/blog/wp-content/uploads/sites/82/2010/06/Diseno-en-Alba-Confinada.pdf>, sección 3.6 | Las mismas hipótesis: confinamientos sin momento, y la dala con la tracción del empuje. |

Ese `F` usa el momento a media altura. Aquí el castillo que tira y el pie que se comprime usan el de la base, `V h/(2B)` más: es lo que pide el equilibrio de un puntal de esquina a esquina, y queda del lado seguro. Sus cortantes, `1,5 V Lₘ/(L (N_c + 1))`, suponen un reparto entre el puntal y los castillos: la mitad en un muro de un paño, que es `push_on_ties = 0.5`. A la dala le da la mitad de la tracción, `V Lₘ/(2 L)`. Aquí recibe `Vᵢ` entera, que queda del lado seguro, y `push_on_ties` no la reduce.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Paneles de 2 y 3 m, tres alturas de corte, los dos sentidos y con tracción | A mano | 10⁻⁹ |
| Cuatro paneles desiguales, cuatro ternas de fuerzas | Equilibrio de cada corte y de cada puntal, y momentos respecto al otro extremo en el pie | 10⁻⁹ |
| Muro oblicuo de dos pisos de láminas con castillos y dalas de barras | Solo las cargas de encima, a mano, con las resistencias de sus secciones | 10⁻⁹ |
| Muro de una barra a 0,9999 y 1,0001 del cortante que lo agrieta; con eje local z y con la barra hacia abajo | A mano, y entre sí | 10⁻⁹ |
| Las mismas láminas como grupo y como banda | Entre sí | 10⁻⁶ |
| Espectro | Recorrido aparte de las filas, con el cortante en los dos sentidos | 10⁻⁹ |

Límites:

- Un solo puntal por panel. Con paneles mucho más largos que altos se abren varias grietas; hace falta otro castillo o un modelo no lineal.
- El reparto del empuje entre castillo y dala necesita el ancho de contacto, que es empírico. Sin dato se toma el caso peor de cada uno.
- La compresión del puntal se da sin comparar: su ancho y la resistencia de la mampostería inclinada salen de ensayos.
- No se comparan juntos la tracción y el cortante de un castillo: la regla, como el corte por fricción, es de cada norma. Las dos fuerzas se dan por separado, cada una con su caso.
- Lo que la losa dobla la dala, y lo que va fuera del plano, sigue siendo lo del análisis.
- El análisis no se repite con el muro agrietado: el reparto entre muros es el que dé la rigidez del modelo.

## 7. Castillo de varios muros

Amp, subagente · 2027-01-01. `shared` en los castillos de `confinement`, y `shared_ties` en los resultados. Derivación propia.

**Reparto.** Un corte horizontal del conjunto cruza los muros y la barra del castillo. Cada muro agrietado `w` equilibra su corte con sus castillos y sus puntales, como en la sección 6, y da `T_w` al castillo común. Si `k` de esos cortes llevan la barra, su axil elástico `N` está `k` veces en la suma de los cortes y una en el conjunto. Como actúa en el eje del castillo, lo que sobra o falta se pone ahí:

```text
T = Σ T_w + (1 − k) N
```

Un muro sin agrietar no pasa nada al castillo: sus láminas siguen con lo suyo. Sin ninguno agrietado, `T = N`.

**Equilibrio.** La suma de fuerzas verticales es exacta, y la de momentos también, con dos cosas que no son axiles de castillos:

- el momento fuera del plano de cada muro, que sigue en él;
- la flexión propia de la barra, que está en los `k` cortes y cuenta `k − 1` veces de más. Con la barra en un solo corte desaparece.

No hace falta que los muros tengan dos castillos, ni que formen un ángulo dado: cada `T_w` sale del equilibrio de su corte completo.

**Por qué el momento fuera del plano no pasa al castillo.** En una esquina de dos muros con dos castillos cada uno hay tres axiles y tres ecuaciones, y se podría resolver solo con ellos. En la esquina medida, de 4 y 3 m, daría 163,667 kN en vez de 162,280: la diferencia son `2,263/4 + 2,461/3` de esos momentos. Pero:

1. el análisis los da repartidos a lo largo de cada muro, y pasarlos a la esquina rompe el equilibrio de cada corte;
2. con más de dos muros hay más de una solución, y con dos seguidos ninguna;
3. el muro ya los comprueba con `out_of_plane`, o los dice en `left_out`. Pasarlos además al castillo los contaría dos veces.

**Compresión.** Un puntal descarga en un extremo del castillo, no en los dos. En cada extremo se suman solo los que llegan a él: la de dos muros cuyos puntales llegan a extremos distintos no es la suma de sus mayores.

**Tramos.** Los muros pueden empezar y acabar a alturas distintas, como uno con una dala intermedia. Entre cada dos de esas alturas están los mismos muros. Los muros que se tocan se pasan fuerza de nudo a nudo a lo largo del castillo, así que `T_w` va a saltos. Por eso la suma se hace en los extremos del tramo y, dentro, solo donde todos los muros agrietados tienen un corte. Una franja con `positions` necesita una en cada extremo; sin ella, la entrada se rechaza.

**Espectro.** El máximo de una suma no es la suma de los máximos, así que `T` se combina modo a modo. Con el estado de cada muro fijo, todo en `T` es lineal en las fuerzas menos la subida del puntal, `|V| h / b`. Esa es la mayor de dos formas lineales, una por sentido del puntal. Con `σ` el sentido de cada muro agrietado:

```text
T = máx_σ L_σ        pico(T) = máx_σ [ L_σ(estático) + f · comb(L_σ) ]
```

`comb` es la misma combinación modal, direccional y de torsión accidental que da las demás respuestas: `L_σ` es una respuesta más, con un valor por modo. El pico del mayor de varias funciones es el mayor de sus picos, así que la igualdad es exacta dentro del método espectral. Se prueban todos los `σ`, a lo más 2⁴ en una cruz.

La compresión en un extremo del muro es `−línea`, sin puntal, y por tanto lineal. Entre los extremos de un muro, como el alto donde acaba el bajo, es `−línea` menos la subida: la menor de varias formas lineales. Cualquiera de ellas la acota, y se toma el menor de sus picos. Es el único sitio donde queda una cota.

`walls` y `bars` son los valores de cada parte cuando el total es máximo, `C_ij/√C_ii`, y por eso suman `force`.

**Agrietamiento con espectro.** No es lineal y no se combina. Cada muro está agrietado o no según su propio registro, que compara el cortante mayor con el axil más desfavorable de todos los casos. Una grieta no se cierra, así que el muro queda agrietado en todos los casos y en los dos sentidos. Eso no queda del lado inseguro:

1. un muro que el registro da por entero no llega a su cortante de fisuración con ningún par de axil y cortante del espectro, y su castillo no recibe puntal;
2. el agrietado toma el puntal de la fuerza entera del análisis elástico, sin descontar lo que la grieta alivia;
3. dados los estados, el pico es el de la fórmula de arriba, no una estimación.

Lo que no se da es la fuerza con otro reparto de estados, por ejemplo con un muro entero que se agrieta después: si interesa, su tracción diagonal se baja en la entrada.

Hasta esta versión se sumaban los extremos de cada término. Era seguro y muy alto: 260,8 kN a tracción en la esquina de láminas de la tabla, donde la fuerza de un solo sentido es 74,3.

**Tramos de un solo muro y cada caso.** `shared_ties_detail` da un registro donde solo un muro tiene el castillo, con la misma fórmula. Un grupo solo tiene cortes en sus pisos, e interpolar entre ellos no vale si otro muro le pasa fuerza a media altura: en la prueba de 2,8 m con un muro de 1,13 m daba 110 kN en vez de 61. Por eso el motor añade entonces una franja interna con las piezas del grupo y un corte en cada altura donde otro muro empieza o acaba. No sale en los resultados. Si el registro del muro no lo da por agrietado, su estado para el castillo se mira también en esos cortes: el cortante puede ser mayor entre pisos que en ellos.

**Empujes.** Los de dos muros que llegan al mismo extremo tienen por resultante su suma vectorial. Lo que resiste una sección a un cortante oblicuo depende de sus ramas y de la regla de interacción de cada norma: no se combinan.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Esquina de 4 y 3 m de barras sueltas, tres casos, los dos agrietados, uno solo o ninguno, y la barra en los dos cortes, en uno o en ninguno | A mano; no depende de dónde esté la barra | 10⁻⁹ |
| Castillo interior de un muro de 2 y 3 m con otros dos a 53° y a −90°, por grupo, franja y barra hacia abajo | A mano | 10⁻⁹ |
| Muro de una pieza junto a otro con dala intermedia | A mano, por tramos | 10⁻⁹ |
| Esquina y T de láminas, con un muro sin agrietar | Solo las cargas: fuerza y dos momentos de todo el conjunto en el pie | 0,1 N y 0,1 N·m |
| Espectro con una masa, en X y en Y | Las dos combinaciones estáticas equivalentes | 10⁻⁹ |
| Dos muros sueltos con un modo cada uno, CQC con las dos en fase y en contra, tres reglas de direcciones y uno sin agrietar | A mano, con la correlación de los dos modos | 10⁻⁹ |
| Esquina, T a 53° y cruz de cuatro muros de láminas, con todos los modos, CQC y una o dos direcciones | Aparte, en Python: cada modo como caso estático, el equilibrio de cada corte, los sentidos y la CQC | 10⁻⁶ kN |
| Cuatro cargas de la esquina de 4 y 3 m, una a una | 163,67; 61,0 y 41,67; 72,67; 223,67 kN a mano, con barras sueltas | 10⁻⁹ |
| La misma de láminas, como grupo | 162,71; 59,67 y 41,50; 71,62; 222,66 kN contra la tabla: falta el momento fuera del plano | 2,2 % |
| Grupo que solo se agrieta a media altura | 83,333 kN a mano; su registro, sin esos cortes, dice que está entero | 10⁻⁹ |
| Encima de un muro bajo que tira del alto | 61 kN a tracción y 30 a compresión, a mano | 10⁻⁹ |

Límites:

- El momento fuera del plano se comprueba en cada muro. Si su mampostería no lo resiste, hace falta otro castillo o un modelo no lineal: el equilibrio no dice adónde va.
- En un castillo interior, el muro que lleva la barra en su corte reparte su axil por longitud, como en la sección 6; si no la lleva, el axil va entero al castillo. Los dos repartos están en equilibrio.
- Con espectro, la compresión entre los extremos de un muro es una cota.
- Sin `shared_ties_detail`, un grupo se interpola entre sus pisos donde otro muro acaba a media altura. Con él se corta ahí. No es lo normal para no cambiar resultados anteriores.
