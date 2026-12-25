# Bitácora de sala limpia · ENG-ANL-023

- Ticket / PR: MAM-1055, cabos sueltos entre análisis y diseño. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: cortes de banda entre nudos (`engine-analysis`, `strips.rs`); `shear_stiffness` de `deflections` y `torsion` de `capacity_shears`, en `concrete_design`; `struts` y `ties.anchorage` del `concrete` de un grupo de pilotes, con `Struts::stresses` en `engine-geo`; `API-W-COMBINED-PRESCRIBED`; `modal` de `response_spectrum`.
- Fuentes permitidas usadas: ninguna. Es estática y geometría.
- Derivaciones propias: las de las secciones 1 a 4.
- Código de terceros copiado: ninguno.
- Validación: las pruebas de la sección 5.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Corte de una banda entre nudos

Un plano parte un elemento. La parte de fuera está en equilibrio con lo que le hacen sus nudos, `f = K u − p`, las cargas que actúan sobre ella y lo que le hace la otra parte. La fuerza del corte es

```text
S = Σ (nudos de fuera) f + Σ (cargas más allá del plano)
```

El segundo sumando faltaba: antes solo era exacto en las líneas de nudos. En una barra es la integral de la carga entre el plano y su extremo, con su brazo; una carga puntual en el mismo plano cuenta fuera, como los nudos. En una lámina se recorta su polígono con el plano, y con el nivel del agua si lo hay, y se integra por triángulos con los puntos medios de sus lados, exactos para el momento de una presión lineal.

En una línea de nudos no cambia nada. Siguen en los nudos las cargas de borde y las que varían dentro de una lámina, que el elemento ya convirtió. Los análisis no lineales también llaman a `Cuts::add_loads`: con piezas elásticas dan los mismos cortes que `linearStatic`.

## 2. Flecha con cortante

`w' = θ + V/(G As)`, así que el cortante añade `∫V dx/(G As)`. Con `Vy = −Mz'` y `Vz = My'` sale de la diferencia de momentos entre dos secciones, exacta. La cuerda le quita su recta. En un voladizo el cortante no gira la sección empotrada, y no se quita nada. Un salto de momento por un par aplicado no es cortante y no cuenta. Un par repartido a lo largo de la barra sí contaría como cortante.

## 3. Torsión con rótulas

Las rótulas no dan la torsión, que viene del análisis en la misma sección y combinación. Se suma al cortante con las reglas de la sección: bielas, estribos y resistencia sin estribos. Es opcional para no cambiar resultados anteriores.

## 4. Bielas y nudos de un encepado

La celosía es la de ENG-GEO-017. Una biela de fuerza `F` y ángulo `θ` sale de un pilote de área `A` y ancho `b` a través de ella. La proyección del prisma del nudo, de altura `h`, en el plano normal a la biela es

```text
A sin θ + b h cos θ
```

En el pilar, la presión es uniforme en la parte centrada en la resultante: en un rectángulo, `(a − 2|ex|)(b − 2|ey|)`; en un círculo, la lente de dos círculos separados `2e`. A cada biela le toca la parte `R/ΣR` de esa área, y su tensión es `ΣR/(A' sin² θ)`. No se cuenta la altura de ese nudo, del lado seguro. Las bielas horizontales entre nudos superiores no se comparan.

El anclaje resiste `As f · min(1, disponible/necesaria)`: la longitud necesaria la da quien llama.

Con espectro la tensión de la biela no es convexa en las reacciones y no basta con las esquinas: se rechaza.

## 5. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Banda sobre una barra inclinada con carga uniforme, trapecial, dos puntuales y un par, cortada entre nudos | El diagrama de la barra, que sale de otro código | 10⁻⁷ de 10⁵ N |
| Muro girado con viento, peso y agua, cortado dentro de sus láminas | `q b s`, `q b s²/2`, `γ b s²/2` y `γ b s³/6` | 10⁻⁷ de 10⁵ N |
| Flecha con cortante de una viga biapoyada, y de un tramo con su cuerda, en y y z | Flexión a mano más `M/(G As)` | 10⁻⁶ |
| Voladizo empotrado en el inicio o en el final | `qL⁴/8EI + PL³/3EI + (qL²/2 + PL)/(G As)` | 10⁻⁶ |
| Torsión con rótulas, y sin pedirla | `V/VR + T/TR` con la torsión de la barra | 10⁻⁸ |
| Bielas y nudos con dos reacciones distintas, pilote redondo y rectangular girado | A mano; la lente, por 200 000 franjas | 10⁻¹²; 10⁻⁶ |
| Encepado de cuatro pilotes en `piles` | A mano | 10⁻⁹ |
| SRSS y CQC desde `Structure` | La entrada con cada nombre | Igual |

## 6. Aviso de prescritos

Un apoyo fijo sale como prescrito cero, y avisaba en todas las combinaciones. Un factor no cambia un cero. Ahora solo avisa si alguno no es cero. Cambia el estado de `warning` a `ok` y la salida de 1 a 0 en las combinaciones sin asentamiento; los números son los mismos.
