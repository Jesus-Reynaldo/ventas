# Ventas, caja, stock por lote y medios de pago

Estado: borrador de diseño. Esquema: [003_ventas_caja.sql](003_ventas_caja.sql), que se aplica después del [001](001_catalogo_lotes.md) y el [002](002_promociones_fidelidad.md). Todavía no está integrado en la aplicación.

## Alcance

Solo se guardan **ventas confirmadas**; el carrito vive en la aplicación. Una venta se confirma en una única transacción `BEGIN IMMEDIATE` que contiene la venta, sus líneas, el stock por lote, los pagos, los descuentos y los puntos. No incluye la factura SIAT, que se modelará aparte, ni cuentas por cobrar.

## Tablas

```
punto_venta ─< turno_caja ─< movimiento_caja
turno_caja ─< venta ─< venta_detalle ─< venta_detalle_lote >─ lote
                │            └──< descuento_aplicado (002)
                ├─< pago >─ medio_pago
                └─ cliente / programa_puntos (002)
venta_detalle_lote ── movimiento_stock (001)
venta ─< devolucion ─< devolucion_detalle ─< devolucion_detalle_lote ── movimiento_stock
```

| Tabla | Contenido |
|---|---|
| `punto_venta` | Cada caja física |
| `turno_caja` | Apertura, cierre y arqueo del efectivo |
| `movimiento_caja` | Ingresos, retiros y gastos en efectivo que no son ventas |
| `medio_pago` | Efectivo, tarjeta, QR y transferencia (configurables) |
| `venta` | Cabecera con totales y descuentos |
| `venta_detalle` | Línea: presentación, precio, cantidades y descuentos, con copia de los datos al vender |
| `venta_detalle_lote` | Tramo de una línea servido por un lote, enlazado a su movimiento de stock |
| `pago` | Uno por medio de pago usado |
| `devolucion`, `devolucion_detalle`, `devolucion_detalle_lote` | Devoluciones y anulaciones, con su movimiento de stock |

## Cómo se confirma una venta

1. Calcular precios, promociones, descuentos manuales, canje y puntos, según el 002.
2. Asignar lotes con FEFO y detectar la excepción si se elige otro lote.
3. Abrir la transacción `BEGIN IMMEDIATE`.
4. Insertar: `venta`, `venta_detalle`, un `movimiento_stock` de tipo `VENTA` por tramo con `referencia_tipo = 'VENTA_DETALLE'`, `venta_detalle_lote`, `pago`, `descuento_aplicado`, y los movimientos y asignaciones de puntos con `acumulacion_venta`.
5. Consultar `v_venta_descuadre` para esa venta. Si devuelve filas, `ROLLBACK`.
6. `COMMIT`.

El `clave_operacion` de la venta y de cada movimiento evita duplicar una venta ante un reintento.

## Reglas

La columna "Control" indica dónde se hace cumplir: **BD** (el esquema, probado), **Vista** (`v_venta_descuadre`, que la aplicación debe consultar antes de confirmar) o **App** (pendiente de programar).

### Caja y turnos

| ID | Regla | Control |
|---|---|---|
| K1 | Un punto de venta tiene como máximo un turno abierto, y un usuario también | BD |
| K2 | Se vende solo en un turno abierto del mismo usuario y punto de venta | BD |
| K3 | Efectivo esperado = apertura + cobros en efectivo ± movimientos de caja − reembolsos en efectivo | BD (vista `v_turno_efectivo`) |
| K4 | Al cerrar, el efectivo esperado debe coincidir con el calculado; la diferencia con el contado exige observación | BD |
| K5 | Un turno cerrado no se reabre ni admite ventas, movimientos o devoluciones nuevas | BD |
| K6 | Los retiros y gastos llevan motivo; quién puede hacerlos y cuándo exigen autorización queda en la aplicación | BD (motivo) / App |
| K7 | Los cobros por tarjeta, QR y transferencia se concilian por medio (`v_turno_por_medio`); no forman parte del efectivo | Vista |

La base guarda el efectivo contado en total, no por denominación.

### Venta y líneas

| ID | Regla | Control |
|---|---|---|
| V1 | `total = bruto − descuento de líneas − descuento adicional` | BD |
| V2 | Los totales de la cabecera coinciden con la suma de las líneas | Vista |
| V3 | La línea guarda nombre, factor, precio, categoría y condición de antimicrobiano al vender; deben coincidir con el catálogo y con un precio de esa presentación | BD |
| V4 | Se vende solo una presentación activa y con `se_vende` | BD |
| V5 | `cantidad_base = cantidad × factor`; `bruto = cantidad × precio`; `neto = bruto − descuento` | BD |
| V6 | Una venta confirmada no se edita ni se elimina; solo puede pasar de `COMPLETADA` a `ANULADA` | BD |
| V7 | `numero` es un correlativo por punto de venta, no un número fiscal. La aplicación lo asigna dentro de la transacción | BD (único) / App |
| V8 | Con programa de puntos, la venta debe tener cliente | BD |
| V9 | Una línea no se vende sin la receta y los libros que exige su categoría | Vista (ver [004](004_recetas_libros.md)) |

### Stock por lote

| ID | Regla | Control |
|---|---|---|
| T1 | Cada tramo está respaldado por un movimiento `VENTA` del mismo lote y ubicación, con la cantidad negativa del tramo | BD |
| T2 | El lote debe ser del producto de la línea | BD |
| T3 | Los tramos de una línea suman exactamente su cantidad base | BD (no excede) y Vista (exacta) |
| T4 | Venta de lotes vencidos, no disponibles o desde ubicaciones sin venta: rechazada | BD (001) |
| T5 | FEFO: vence primero, sale primero. Elegir otro lote exige marcar la excepción, con motivo y autorizador | BD (datos) / App (decisión) |
| T6 | El stock no queda negativo | BD (001) |

La base de datos no verifica que el lote asignado sea el que vence primero. La aplicación debe seleccionarlo, y hay que probar el orden FEFO con lotes vencidos y bloqueados.

### Descuentos

| ID | Regla | Control |
|---|---|---|
| D1 | El descuento manual se guarda por línea. Uno "al total" se reparte entre las líneas al confirmar | BD |
| D2 | Un descuento manual sin tope del rol (0 % si no hay configuración) exige autorización de otro usuario cuyo rol pueda autorizar y tenga tope suficiente | BD |
| D3 | El descuento de cada línea coincide con sus descuentos aplicados | Vista |
| D4 | El canje de puntos recae solo en líneas elegibles; su monto, valor y tope se verifican | BD (línea elegible) y Vista (monto, valor, tope) |
| D5 | La elegibilidad de cada línea coincide con la configuración del programa | BD |

### Medios de pago

| ID | Regla | Control |
|---|---|---|
| M1 | Los pagos suman el total de la venta | Vista |
| M2 | Solo el efectivo puede entregar más que el monto; el vuelto no es un pago | BD |
| M3 | Tarjeta, QR y transferencia exigen referencia | BD |
| M4 | El medio de pago debe estar activo | BD |
| M5 | `codigo_siat` queda vacío hasta confirmar el catálogo vigente; no se asume ninguno | Pendiente |
| M6 | No hay ventas a crédito, pagos parciales posteriores ni propinas | Fuera de alcance |

### Devoluciones y anulaciones

| ID | Regla | Control |
|---|---|---|
| R1 | Se devuelve solo lo vendido y no devuelto antes, en la presentación vendida | BD |
| R2 | Cada devolución de línea debe repartirse entre los lotes de los tramos vendidos | BD (no excede) y Vista (completa) |
| R3 | Lo devuelto entra a una ubicación sin venta y queda para revisión | BD |
| R4 | Una `ANULACION` cubre todas las líneas; solo después la venta puede pasar a `ANULADA` | BD (existe) y Vista (cobertura) |
| R5 | El reembolso exige medio de pago; el efectivo reembolsado reduce el esperado del turno que lo entrega | BD |
| R6 | Los puntos restituidos y revertidos se calculan según el 002 y se vinculan con `movimiento_puntos.devolucion_id` | App |
| R7 | La devolución la registra el usuario del turno abierto; quién la autoriza y los plazos quedan en la aplicación | BD (turno) / App |
| R8 | Una venta anulada no admite devoluciones | BD |

Las cifras de una devolución (`neto_devuelto`, puntos y reembolso) las calcula la aplicación y no se verifican en la base.

## Comprobante cuando no hay facturación configurada

Esta sección es una propuesta; las condiciones legales no están verificadas.

**La venta puede registrarse sin la API de facturación, pero ese registro no es una factura.** Un recibo o nota de venta interna no tiene validez fiscal. Por eso el modo de facturación debe ser una configuración explícita de la instalación:

| Modo | Comportamiento |
|---|---|
| `FISCAL` | La venta genera una factura vía SIAT. Si la configuración está incompleta (token, códigos, autorización), **no se permite vender** hasta completarla |
| `FISCAL` y sin conexión | Se usa la contingencia: la factura se emite fuera de línea y se envía después, dentro de los plazos de la norma. No se reemplaza por un recibo |
| `SIN_FACTURA` | Solo para farmacias que no deban facturar o durante pruebas y capacitación. Se imprime una **nota de venta no fiscal** con la leyenda "No válido como factura" |

Reglas propuestas:
- No hay cambio automático de `FISCAL` a un recibo; cambiar de modo exige un administrador y queda en la auditoría.
- Las ventas en `SIN_FACTURA` quedan marcadas con ese modo y no se facturan después sin un procedimiento aprobado.
- La nota de venta usa `venta.numero` y su correlativo no sustituye al número fiscal.
- Hasta tener el modelo de facturación, no se debe usar el sistema en una farmacia obligada a emitir facturas.

**Por confirmar con el SIN o un contador:** si la farmacia está obligada a facturar y en qué casos puede entregar un comprobante interno, y si una venta registrada así puede facturarse después. El modelo de facturación [005](005_facturacion_siat.md) añade la configuración, el documento fiscal y sus estados, y hace cumplir estos modos en `v_venta_descuadre`.

## Supuestos y pendientes

| Tema | Situación |
|---|---|
| Rol del usuario | Se agregó `usuario.rol` mínimo; el módulo de usuarios definirá roles y permisos |
| Topes de descuento por rol | Sin valores iniciales; ver el 002 |
| Recetas y libros de control | Modelados en [004](004_recetas_libros.md) |
| Arqueo por denominaciones y múltiples cajas | Fuera del alcance de este bloque |
| Fecha local | Bolivia usa UTC-4; `fecha_local` debe coincidir con `fecha_hora` |
| Facturación, factura de contingencia y anulación fiscal | Módulo `005`, sujeto a la documentación vigente del SIN |
| Cantidad de cajas por sucursal | Sin respuesta; el esquema admite varias, y el tamaño de la PC principal queda por validar |
