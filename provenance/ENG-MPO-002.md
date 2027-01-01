# Bitácora de sala limpia · ENG-MPO-002

- Ticket / PR: MAM-1055, mampostería con las fuerzas del análisis. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `masonry_design` en `engine-input/1` y en `results/1`, y `engine_design::masonry::demand`. Los modos, las diagonales y el muro que se dobla son los de ENG-MPO-001, sin cambios.
- Fuentes permitidas usadas: en las secciones 1 a 5, ninguna; es estática. En la 6, las que cita, solo para comparar.
- Derivaciones propias: las de las secciones 1 a 3 y 6.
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
