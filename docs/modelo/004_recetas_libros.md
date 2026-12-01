# Recetas, libros de control y devoluciones sanitarias

Estado: borrador de diseño. Esquema: [004_recetas_libros.sql](004_recetas_libros.sql), que se aplica después del [001](001_catalogo_lotes.md), [002](002_promociones_fidelidad.md) y [003](003_ventas_caja.md). Todavía no está integrado en la aplicación.

La facturación SIAT es el módulo [005](005_facturacion_siat.md).

## Qué dice la normativa (y qué no se verificó)

Fuentes consultadas por búsqueda; no se leyeron completas ni se confirmó su vigencia:

- Los estupefacientes se dispensan con **receta valorada** y los psicotrópicos con **receta archivada**; ambas quedan retenidas en la farmacia. [Manual de AGEMED](http://agemed.minsalud.gob.bo/reg-far/22.htm) y [circular 35/2023](https://www.agemed.gob.bo/circulares/2023/CIRCULAR-35-2023.pdf).
- El regente numera, sella y archiva las recetas en orden correlativo, y se llevan libros de control de estupefacientes y de psicotrópicos, con informes trimestrales y anuales a la Jefatura de Farmacias del SEDES. Mismas fuentes y [DS 25235](https://www.lexivox.org/norms/BO-DS-25235.html).
- La **receta valorada** de estupefacientes no se despacharía después de **5 días** de su emisión, según la búsqueda sobre el DS 25235 y la circular de 2023. No encontré un plazo fiable para las recetas archivadas ni para las simples.
- No verifiqué el formato exacto de los informes al SEDES ni las columnas de los libros.

La vigencia es una **configuración obligatoria** en `politica_receta`. Valores iniciales confirmados por el usuario el 2026-12-01 (días calendario): **valorada 5**, **archivada 10** y **simple 15**. Solo el de la valorada coincide con las fuentes consultadas; los otros dos son valores de la farmacia, ajustables por el regente según el SEDES. Si `vigencia_dias` queda nulo, no se confirman ventas con ese tipo de receta (`VIGENCIA_NO_CONFIGURADA`).

Cada cambio de la política exige el usuario que lo hace y queda en `politica_receta_historial`. La política es una por instalación (una sucursal); si hubiera reglas distintas por sucursal o departamento, se añade `sucursal_id` a la clave.

## Niveles de control

| Nivel | Productos | Receta | Retención | Libro oficial |
|---|---|---|---|---|
| Libre | Categoría `LIBRE` sin antimicrobiano | No | — | No |
| Simple | Categoría `RECETA` y **todo antimicrobiano**, aunque su categoría sea `LIBRE` | `SIMPLE` (cualquier tipo de receta la satisface) | No (por defecto) | **No**, solo se registra la prescripción |
| Psicotrópico | `PSICOTROPICO` | `ARCHIVADA` exacta | Sí | Libro de psicotrópicos |
| Estupefaciente | `ESTUPEFACIENTE` | `VALORADA` exacta | Sí | Libro de estupefacientes |

El nivel que exige cada producto lo calcula la vista `v_requisito_receta`. El libro lo define `categoria_control.libro`.

## Tablas

```
politica_receta (vigencia y retención por tipo)
receta ─< receta_item >─ principio_activo
receta_item ─< dispensacion >─ venta_detalle (003)
venta ── venta_retiro
asiento_libro >─ movimiento_stock (001) / lote / producto / receta / venta_detalle
ubicacion.tipo (GENERAL, CUARENTENA, DESTRUCCION) · producto.cadena_frio · categoria_control.libro
```

| Tabla | Contenido |
|---|---|
| `receta` | Tipo, número de formulario, fecha de emisión, médico (nombre y matrícula), paciente (nombre y documento), retención y código de archivo |
| `receta_item` | Lo prescrito, por principio activo y cantidad en la unidad base del producto despachado |
| `dispensacion` | Qué parte de una receta cubre cada línea de venta |
| `venta_retiro` | Nombre, documento y relación de quien retira en caja |
| `asiento_libro` | Kardex oficial, un asiento por movimiento de stock de un producto con libro |

Cambios en tablas anteriores: columna `libro` en `categoria_control`, `cadena_frio` en `producto` y `tipo` en `ubicacion`, que nunca permite venta si es cuarentena o destrucción.

## Datos que se guardan

| Dato | Dónde | Control |
|---|---|---|
| Fecha de emisión | `receta.fecha_emision` | No puede ser posterior al registro (BD) |
| Médico: nombre y matrícula | `receta` | Obligatorios, no vacíos (BD) |
| Paciente: nombre, tipo y número de documento | `receta` | Obligatorios, no vacíos (BD) |
| Persona que retira: nombre, documento y relación | `venta_retiro` | Obligatorios; una sola por venta (BD). Que exista lo comprueba la vista |
| Número del formulario oficial | `receta.numero_formulario` | Único por tipo; obligatorio si la política lo exige (BD) |
| Archivo de la receta retenida | `receta.retenida`, `codigo_archivo`, `referencia_digital` | El código es obligatorio si está retenida y único (BD) |

No se guardan diagnósticos ni otros datos clínicos. Los datos de médicos, pacientes y retirantes son personales: la aplicación debe limitar quién los ve y no incluirlos en logs.

El médico y el paciente se guardan como datos de la receta, no como registros reutilizables. Una tabla de médicos se puede añadir después sin cambiar las reglas.

## Bloqueo transaccional

`v_venta_descuadre` ahora incluye los controles de recetas y libros, además de los del 003. Una venta se confirma solo si la vista devuelve cero filas para ella. Los problemas que añade:

| Problema | Cuándo aparece |
|---|---|
| `LINEA_SIN_RECETA` | La línea exige receta y lo dispensado no suma su cantidad |
| `RETIRANTE_FALTANTE` | La venta tiene una línea que exige receta y no hay datos de quien retira |
| `RECETA_ANULADA` | La receta usada está anulada |
| `RECETA_FUTURA` | La emisión es posterior a la fecha de la venta |
| `RECETA_VENCIDA` | La venta es posterior a la emisión más `vigencia_dias` (el último día es válido) |
| `VIGENCIA_NO_CONFIGURADA` | El tipo de receta no tiene `vigencia_dias` |
| `RECETA_DE_TIPO_INSUFICIENTE` | Un psicotrópico sin receta archivada, o un estupefaciente sin valorada |
| `LIBRO_FALTANTE` | Un tramo de producto con libro no tiene asiento |
| `LIBRO_FALTANTE_EN_DEVOLUCION` | Lo mismo para un tramo devuelto |

Además, la base de datos rechaza al insertar:
- Dispensar un producto que no contiene el principio activo recetado.
- Dispensar más de lo prescrito (sumando todas las ventas completadas) o más que la línea.
- Anular una receta ya dispensada en una venta completada.
- Un asiento de egreso sin una receta dispensada en esa línea.

Orden en la transacción de venta (continúa el del 003): después de los tramos de lote y los pagos, `dispensacion`, `venta_retiro` y `asiento_libro`; al final, la consulta a la vista.

## Libros de control

Los asientos son un registro sin ediciones, uno por cada movimiento de stock de un producto con libro, salvo los traslados entre ubicaciones.

| Tipo de asiento | Movimiento de stock | Exige |
|---|---|---|
| `SALDO_INICIAL` | `SALDO_INICIAL` | — |
| `INGRESO` | `COMPRA` | Documento de referencia (autorización o factura de compra) |
| `EGRESO_VENTA` | `VENTA` | Línea de venta y receta dispensada en esa línea |
| `DEVOLUCION_CLIENTE` | `DEVOLUCION_CLIENTE` | — |
| `BAJA` | `BAJA_VENCIMIENTO` o `BAJA_DANO` | Documento de referencia (acta de destrucción) |
| `DEVOLUCION_PROVEEDOR` | `DEVOLUCION_PROVEEDOR` | Documento de referencia |
| `AJUSTE` | `AJUSTE` | Motivo |

Reglas verificadas por la base de datos: el asiento coincide con su movimiento (lote, cantidad, tipo y libro del producto); la numeración es correlativa por libro, sin saltos; el saldo es el anterior más la cantidad y nunca queda negativo; los asientos no se editan ni eliminan.

**Controles fuera de la venta:** `v_libro_descuadre` señala movimientos de productos con libro sin asiento y diferencias entre el saldo del libro y el stock total del producto. Hay que consultarla en compras, bajas y ajustes.

**Reportes:**
- `v_libro_kardex`: cada asiento con producto, lote, receta, médico, paciente, quien retira y documento de referencia.
- `v_libro_informe_mensual`: ingresos, egresos por ventas, devoluciones, bajas y saldo final por mes, libro y producto. Los informes trimestrales y anuales se arman sumando meses; el saldo inicial es el final del mes anterior.

Estas vistas entregan los datos. **El formato oficial de los informes al SEDES no se verificó** y debe confirmarse antes de generarlos.

El rastro de quién autorizó la entrada de un controlado lo lleva el módulo de compras ([006](006_compras_proveedores.md)): la autorización, su vigencia y su cantidad máxima. En el asiento, `documento_referencia` conserva su número.

## Devoluciones sanitarias

| Regla | Control |
|---|---|
| Lo devuelto de un producto con libro o cadena de frío entra a una ubicación de cuarentena o destrucción, nunca a una general | BD |
| Desde cuarentena o destrucción solo sale por baja, ajuste o devolución al proveedor; un traslado a otra ubicación se rechaza | BD |
| Una devolución de producto con libro necesita su asiento `DEVOLUCION_CLIENTE`; la destrucción, un asiento `BAJA` con acta | Vista y BD |
| Los productos comunes siguen la regla S12 del 001: ubicación sin venta, y pueden volver a venderse tras una revisión | BD (003) |
| El lote no cambia de estado: las unidades devueltas están en otra ubicación y el resto sigue vendible | Diseño |

La cuarentena aplica a toda devolución de esos productos, también si el cliente la devuelve sin abrir. Si la normativa permite reintegrar algún caso, debe definirse aparte.

## Pruebas

Las suites están en `docs/modelo/pruebas/` y usan una base SQLite en memoria. Para ejecutarlas:

```
python pruebas/probar_esquema.py 001_catalogo_lotes.sql
python pruebas/probar_002.py 001_catalogo_lotes.sql 002_promociones_fidelidad.sql
python pruebas/probar_003.py 001_catalogo_lotes.sql 002_promociones_fidelidad.sql 003_ventas_caja.sql
python pruebas/probar_004.py 001_catalogo_lotes.sql 002_promociones_fidelidad.sql 003_ventas_caja.sql 004_recetas_libros.sql
```

`probar_004.py` cubre 87 comprobaciones: datos obligatorios y duplicados de recetas, vigencia (último día válido y un día de más), tipos de receta, antimicrobianos y productos con receta, cantidades, asientos y saldos, retirante, anulaciones y devoluciones sanitarias, incluyendo cadena de frío. Las vigencias de las pruebas son las confirmadas por el usuario (15, 10 y 5 días).

## Pendiente y por confirmar

1. Confirmar con el SEDES o el regente los 10 y 15 días, y los 5 de la valorada en la norma vigente.
2. Confirmado por el usuario: la receta simple de un antimicrobiano no se retiene físicamente.
3. Formato y periodicidad de los informes al SEDES; qué contiene cada libro oficial.
4. Si una receta archivada o valorada puede dispensarse en varias ventas (hoy se permite hasta agotar la cantidad prescrita).
5. Quién puede autorizar ingresos, bajas y ajustes de controlados; permisos del regente farmacéutico.
6. Cómo se destruyen los controlados y los productos de cadena de frío, y qué acta o testigos exige la norma.
7. Medicamentos en otras categorías de control (por ejemplo, de uso hospitalario) que puedan existir.
8. Alcance de la tabla de médicos y pacientes, y política de retención y acceso a datos personales.
9. Cómo se convierte lo prescrito (por principio activo) a la unidad base de cada producto; hoy lo hace la aplicación.
