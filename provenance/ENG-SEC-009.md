# Bitácora de sala limpia · ENG-SEC-009

- Ticket / PR: MAM-1055, bielas y tirantes. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: módulo `struts` de `engine-design`, `mamut_engine.struts`, `trusses` de `concrete_design` y `concreteSections` en `engine-input/1` y `concrete_trusses` en `results/1`.
- Fuentes permitidas usadas: ninguna externa. El teorema del límite inferior de la plasticidad y el método símplex con la regla de Bland son conocimiento general. No se abrió ninguna norma.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/struts.rs`, `crates/engine-api/tests/concrete_trusses.rs` y `bindings/python/tests/`. Fuera del repositorio, contra el optimizador de SciPy en celosías al azar.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

La pieza es una celosía plana con barras de resistencia `Cᵢ` a compresión y `Tᵢ` a tracción. En cada dirección libre de cada nudo, `Σ nᵢ eᵢ + F + λ P = 0`, con `F` las cargas fijas, `P` la que crece y `eᵢ` la dirección de la barra desde el nudo. Se busca el mayor `λ ≥ 0` con `−Cᵢ ≤ nᵢ ≤ Tᵢ`.

Por el teorema del límite inferior, cualquier reparto en equilibrio que no supere la resistencia da una carga segura si las barras son dúctiles. El mayor de ellos es la carga límite de esa celosía. No hacen falta rigideces, y una celosía con más barras de las necesarias suma sus caminos. Una celosía con menos barras sirve si la carga queda en equilibrio.

## 2. Solución

Cada fuerza se separa en compresión y tracción, ambas positivas y con su tope, y el problema es lineal. Se resuelve con el método símplex en dos fases: la primera busca un reparto para las cargas fijas y la segunda aumenta `λ`. Entre las filas que empatan sale la del pivote mayor, que limita el redondeo; tras muchos pasos sin avance decide la regla de Bland, que evita los ciclos. La carga se divide por su mayor componente, así que las unidades no cambian el resultado. Al terminar, el error que queda en las ecuaciones originales se descuenta con la inversa de la base. Después se comprueba el equilibrio de todos los nudos, a 1e-9 de la mayor fuerza de la celosía.

El factor es único. Las fuerzas de las barras pueden no serlo: se da uno de los repartos posibles.

## 3. Ancho de una biela

En un nudo con un apoyo de largo `b` y un tirante que abraza un alto `h`, perpendiculares, la biela con ángulo `θ` respecto al tirante tiene el ancho de la proyección de las dos caras: `b sen θ + h cos θ`.

## 4. Cargas del análisis

La celosía va sobre una banda de `ENG-ANL-014`, con los apoyos al inicio. En cada corte se conocen el axil `N`, el cortante `V` y el par `C = Σ N c`, con `c` la distancia al eje: `C = −Mz` si `c` va según y, y `C = My` si va según z. Pasar la fuerza de un plano a otro que está `d` más lejos suma `d V` a `C`.

Entre dos planos de carga se toma el corte más cercano a la mitad. La carga de un plano es la fuerza en su corte anterior menos la del siguiente, ambas llevadas a ese plano. Las diferencias se cancelan al sumar, así que la celosía tiene al inicio exactamente las fuerzas de la banda, y cada carga entra en el plano más próximo sin perder su momento.

En un plano, `N` y `C` se reparten como bajo una placa rígida, `N/n + (C − N c̄)(cᵢ − c̄)/Σ(cⱼ − c̄)²`, y `V` a partes iguales. Toda la demanda crece a la vez: el uso es `1/λ`, como en las secciones, y hasta 1 la celosía resiste.

Con espectro no se conocen las fuerzas simultáneas en los cortes. Se admite un solo plano de carga y se prueban las ocho combinaciones de los extremos: `N` y `V` del inicio, que tienen todas las cargas, y `C` del corte más cercano al plano, aumentado en `|V|` por la distancia entre ambos. Las cargas que la celosía resiste forman un conjunto convexo, así que resistir los vértices basta para resistir todo lo que hay entre ellos.

## 5. Hormigón, celosía propuesta y elección del acero

Cada nudo es un rectángulo de lados `a` (a lo largo) y `b` (a lo ancho). Una biela de dirección `(cos θ, sen θ)` muestra en él el ancho `|cos θ| b + |sen θ| a`; el menor de los dos extremos, por el espesor y la tensión, es su resistencia. En cada cara, la suma de las componentes de las bielas que empujan sobre ella no supera su área por su tensión: `Σ cᵢ |eᵢ| ≤ A σ`. Es otra fila lineal del mismo problema.

Dos bielas sin nudo común cuyos rectángulos se cruzan usan el mismo hormigón. Con tensiones uniaxiales `σ₁` y `σ₂`, la mayor compresión de la suma no pasa de `σ₁ + σ₂`, así que `c₁/C₁ + c₂/C₂ ≤ 1` queda del lado seguro. No se cuenta el solape de bielas que comparten nudo: ahí mandan las caras.

La celosía propuesta tiene columnas de nudos de cara a cara en el apoyo y en cada plano de carga, con bielas en los dos sentidos en cada paño. Las barras que no ayudan quedan a cero, porque se busca la mayor carga. El número de columnas deja las bielas del primer paño lo más cerca posible de 45°.

Entre las áreas de los tirantes se prueban las combinaciones de menos a más volumen de acero. Más área nunca quita resistencia, así que se saltan las que no superan en nada a otra que ya falló. La primera que resiste todos los casos es la de menor volumen.

El tamaño de los nudos también se puede elegir, de 5 en 5 cm. Las columnas de las caras comparten un ancho y las interiores otro; el inicio y cada plano tienen su propio alto. Así las barras de un tirante conservan su reparto en toda su longitud, y las rectas siguen rectas. El dato es `steel_ratio`, la mayor razón entre el área de un tirante y la del hormigón que abraza, lado por espesor: sin ella ganaría siempre el nudo que solo cumple la compresión, aunque las barras no cupieran. Para cada ancho en las caras, que es el único que mueve los nudos, se prueban dos celosías: con nudos cuadrados, y con los otros lados a la mitad de la distancia al nudo vecino. Se elige primero el menor acero y, con él, el menor ancho en las caras. Después se reducen el ancho interior y cada alto, uno a uno, hasta el menor con el que la celosía aún resiste. El resultado siempre se comprueba entero y no gasta más acero que con nudos cuadrados, pero no se busca el mínimo de todos los lados a la vez. El acero se mide con las longitudes de los nudos de 5 cm, porque un nudo mayor acorta la barra del modelo, no la de la obra. El número de columnas es el de esos nudos, y no cambia con el tamaño.

La sección que acompaña a la celosía recibe el momento y el cortante fuera del plano y la torsión. El axil, el cortante y el momento del plano van enteros en la celosía. La sección es la de la pieza, con todas sus barras, también las de los tirantes.

Los dos usos se suman. Sea `K` el conjunto de tensiones que resiste un punto del hormigón o del acero, convexo y con el cero dentro. Si la celosía equilibra sus fuerzas con uso `u₁`, sus tensiones están en `u₁ K`; las de la sección, en `u₂ K`. La suma equilibra todas las fuerzas y está en `(u₁ + u₂) K`, dentro de `K` si `u₁ + u₂ ≤ 1`. Queda del lado seguro, porque los dos máximos pueden estar en sitios distintos. El uso de la sección es el mayor de sus comprobaciones en ese caso de carga.

El razonamiento pide que en la obra estén las barras de la sección y las áreas de los tirantes; las comunes se ponen una vez. Un tirante elegido con menos área que las barras de la sección no permite quitar estas. 
Si la sección tiene opciones, los estribos van primero, como en las demás secciones: el de menos acero con el que resiste alguna combinación. Con él se recorren las barras de menos a más y se eligen los tirantes para cada una. Gana la menor suma de área de barras por largo de la banda más volumen de tirantes. Se deja de buscar cuando las barras solas, con los tirantes que harían falta sin sección, ya pesan más.

Con `slenderness`, la compresión de la banda añade momento fuera del plano, con el mismo cálculo que en columnas (`ENG-SEC-006`). Ese momento va a la sección; el axil sigue entero en la celosía.

## 6. Comprobaciones

- Muro con las dos diagonales: la suma de dos caminos, cada uno con una barra distinta que manda, a 1e-9.
- Las mismas resistencias de 1e-6 a 1e9 veces, y una barra 1e13 veces más fuerte: el mismo resultado.
- Gravedad que alivia el tirante, levantamiento que lo agota y levantamiento que lo supera.
- Viga de acople con barras en diagonal: `V = 2 T sen α`.
- Doce paños en fila, con tirante o biela que manda en cada uno.
- Doce celosías irregulares de 20 nudos: el mismo factor al partir cada barra en dos y cambiar el orden. Con la regla de Bland sola, falla por redondeo.
- Fuera del repositorio, 4496 celosías al azar de 4 a 72 nudos contra `linprog` de SciPy: el mismo factor, a 4e-12, y las mismas celosías sin solución. La más lenta tardó 0,06 s.
- Fuera del repositorio, 1497 celosías al azar con hormigón, 2740 cruces de bielas y las caras y cruces calculados aparte, contra `linprog`: el mismo factor, a 1e-13, y las mismas sin solución. En 137 manda la cara de un nudo.
- Muro de láminas con dos pisos, empuje en una esquina y gravedad excéntrica: tirantes y bielas de cada panel por momentos a mano, a 1e-7, en los dos sentidos, con los dos ejes locales y con un panel o dos.
- Con espectro: el uso es el de la peor combinación de extremos y cubre el momento en la base.
- Biela, cara a lo largo, cara a lo ancho y dos barras sobre una cara: cada una manda en su caso, con la carga calculada a mano.
- Áreas a un 0,1 % por debajo y por encima de la necesaria: elige la segunda. Sin ninguna suficiente, la mayor y `enough: false`.
- Empuje fuera del plano en una esquina: cortante, momento y torsión de la sección a mano, y aviso solo si falta la sección. El uso total es la suma, y el tirante elegido es el primero que cabe en lo que la sección deja libre.
- Lados que piden el acero y el empuje en cada cara, calculados a mano con dos tensiones: los seis nudos coinciden.
- Sección con cuatro áreas en cada uno de dos grupos y cinco tirantes: la misma elección que al calcular las 16 secciones una a una.
- Esbeltez con curvatura inicial y un cuarto de la carga de pandeo: `N e/(1 − 1/4)`. Con menos rigidez, avisa del pandeo.
- Fuera del repositorio, 16 casos de `steel_ratio` y tensión: la misma celosía escrita a mano, con esos lados, da el mismo uso a 1e-9, y ningún lado interior ni alto puede bajar 5 cm sin que falle.
- Ménsula sin estructura: tirante y cara del nudo a mano.

## 7. Límites

- Solo celosías planas. La propuesta es para piezas rectangulares sin huecos; con huecos hay que darla.
- La celosía propuesta no mueve sus nudos para gastar menos acero. Los lados elegidos son los menores uno a uno, no el mínimo conjunto.
- Los nudos son rectángulos con una tensión por nudo. Que la biela no salga por los lados solo se comprueba en los nudos.
- La resistencia de bielas y nudos, la armadura mínima que da ductilidad y el ángulo mínimo los pone cada norma.
- No calcula flechas ni fisuras.
- La suma de los usos de la celosía y de la sección puede pedir más de lo necesario.
- La esbeltez reparte la compresión en todo el ancho. Un borde comprimido que pueda pandear solo necesita su propia comprobación.
- Al llevar una carga al plano más próximo, las barras entre su sitio y ese plano la notan de forma aproximada; la base, no.
- Con espectro, un plano de carga por celosía, y del lado seguro.
