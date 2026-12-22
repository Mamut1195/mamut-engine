# Clean-room log · ENG-CORE-012 · Sistemas de unidades

- Ticket / PR: MAM-1055
- Author(s): Amp (Claude), a petición de Jonathan Torres Vázquez, 2026-12-22
- Role: implementer
- Contract implemented: ninguno nuevo. `engine-input/1` y `results/1` siguen en SI.
- Permitted sources used: definiciones exactas de unidades: 1 in = 0.0254 m,
  1 ft = 0.3048 m, 1 lb = 0.45359237 kg y gravedad normal 9.80665 m/s². De ellas sale
  1 lbf = 0.45359237 × 9.80665 = 4.4482216152605 N.
- Third-party code copied: none
- Comparison with oracle: no
- Declaration: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."

## Sistemas

Un sistema fija la fuerza F y la longitud L; el tiempo es siempre s. Cualquier magnitud
con dimensión F^a L^b T^c tiene la unidad F^a L^b s^c, así que no aparecen factores
entre fórmulas. La masa es F s²/L: t en kN-m y también en N-mm, porque
N s²/mm = 1000 kg.

Cada unidad se guarda como numerador y denominador. Una unidad decimal redondea una
sola vez: 8e7 mm⁴ es 8e7 / 1e12, el mismo número binario que 8e-5. Por eso un modelo
en N-mm da la misma huella que en SI. Las unidades inglesas pueden diferir en el último dígito.

## Formas de modos

Una forma modal cumple φᵀ M φ = 1 con M en la unidad de masa m del sistema. Con longitud l:

- masa de traslación M/m, luego φ_u se multiplica por √m;
- masa de giro I/(m l²), luego φ_r se multiplica por √m l;
- el factor de participación φᵀ M r se divide por √m.

En pandeo la forma no tiene tamaño: las traslaciones quedan iguales y los giros se
multiplican por l, que conserva la proporción.

## Avisos

| Aviso | Condición | Razón |
| --- | --- | --- |
| `API-W-INPUT-SCALE` | 1e4 ≤ E < 1e9 Pa | Las maderas rondan 1e10 Pa. El límite inferior deja fuera los ejemplos adimensionales |
| `API-W-INPUT-SCALE` | rho > 22600 kg/m³ | Más que el osmio, el elemento más denso. El peso del hormigón o del acero en N/m³ lo supera |
| `API-W-INPUT-SCALE` | √(I/A) > diagonal del modelo | La sección no cabe en la estructura |
| `API-W-LARGE-DISPLACEMENT` | traslación > diagonal del modelo | Fuera del análisis lineal |

Un material de goma con E menor que 1e9 Pa también avisa. Una carga en kN en lugar de N
no avisa: es una carga pequeña válida.

## Validation

- Analítica: equivalencias conocidas, ida y vuelta de cada símbolo, masa modal unitaria
  en cada sistema y flecha de un voladizo.
- Los 68 documentos `engine-input/1` del repositorio dan los mismos bytes que antes.
