# Compras, costos y proveedores

Estado: borrador de diseño. Esquema: [006_compras_proveedores.sql](006_compras_proveedores.sql), que se aplica después del [001](001_catalogo_lotes.md), [003](003_ventas_caja.md) y [004](004_recetas_libros.md). Funciona con o sin el [005](005_facturacion_siat.md). Todavía no está integrado en la aplicación.

Cubre la recepción de mercadería por lote, el costo de cada entrada, la autorización de ingreso de controlados, los pagos al proveedor y las devoluciones al proveedor. Deja de ser texto libre lo que el 001 y el 004 dejaron pendiente: el costo real de cada compra y el rastro de quién autorizó la entrada de un controlado.

## Qué se verificó y qué no

La norma sobre compra de controlados **no se consultó** para este módulo. Lo que el esquema exige es la política que la farmacia decide aplicar, no una exigencia legal confirmada:

| Tema | Estado |
|---|---|
| Quién emite la autorización de ingreso de psicotrópicos y estupefacientes, y con qué datos | Sin verificar. Se guarda emisor, número, fechas y cantidades de forma genérica |
| Que la registre un regente farmacéutico | Decisión de diseño; el rol `REGENTE` es texto en `usuario.rol` hasta definir permisos |
| Rango de temperatura de la cadena de frío (2,0 a 8,0 °C) | Valor habitual de la industria, **sin verificar** para Bolivia; es configurable |
| Datos mínimos de la factura de compra para el crédito fiscal | Sin verificar. Se guardan tipo, número, CUF o autorización, fecha y total |
| Libro de compras del IVA | No incluido |

## Tablas

```
proveedor ─< compra ─< compra_detalle ─< compra_detalle_lote >─ lote
                │            │                   └─ movimiento_stock (001)
                │            └─ autorizacion_ingreso_item >─ autorizacion_ingreso
                ├─< pago_proveedor >─ medio_pago / movimiento_caja (003)
                └─< devolucion_proveedor ─< devolucion_proveedor_lote ── movimiento_stock
producto_proveedor (001): se actualiza al confirmar la compra
config_compra (una fila)
```

| Tabla | Contenido |
|---|---|
| `compra` | Documento del proveedor (tipo, número, CUF, fecha, total), condición contado o crédito y estado |
| `compra_detalle` | Producto, presentación, cantidad comprada y bonificada, costo bruto, descuento y neto de la línea |
| `compra_detalle_lote` | Lotes en que se recibió cada línea, con su ubicación, cantidad, costo y movimiento de stock |
| `autorizacion_ingreso` e `_item` | Documento que respalda la compra de controlados y la cantidad autorizada por producto |
| `pago_proveedor` | Pagos aplicados a una compra, con su retiro de caja si fue en efectivo |
| `devolucion_proveedor` y `_lote` | Mercadería devuelta, motivo, documento y crédito reconocido |
| `config_compra` | Vida útil mínima, tolerancia de variación de costo y rango de frío |

## Flujo de una compra

1. **Borrador.** Se registra la cabecera y las líneas: lo que dice el documento del proveedor. Se puede editar o cancelar. No mueve stock.
2. **Confirmación**, en una transacción `BEGIN IMMEDIATE`, como en la venta:
   1. Crear o reutilizar los lotes (regla L2 del 001).
   2. Por cada lote: insertar el movimiento `COMPRA` con su costo total y luego `compra_detalle_lote`.
   3. Si el producto tiene libro: insertar el asiento `INGRESO` con la autorización como documento de referencia.
   4. Pasar la compra a `CONFIRMADA`.
   5. Consultar `v_compra_descuadre`; **si devuelve filas para la compra, `ROLLBACK`**.
3. **Después.** Una compra confirmada no se edita ni se elimina. Los errores se corrigen con una devolución al proveedor y una compra nueva, o con la anulación del lote (L4 del 001). Los pagos se registran aparte.

El movimiento de stock apunta a la línea (`referencia_tipo = 'COMPRA_DETALLE'`), y `compra_detalle_lote` apunta al movimiento. Así el stock sigue siendo un registro sin ediciones y nunca se escribe `existencia` directamente.

## Reglas

La columna "Control" indica dónde se hace cumplir: **BD** (el esquema), **Vista** (`v_compra_descuadre`, que la aplicación consulta antes de confirmar) o **App**.

### Compra y recepción

| ID | Regla | Control |
|---|---|---|
| CP1 | Un documento del proveedor se registra una sola vez por tipo y número; una compra cancelada libera el número | BD |
| CP2 | Una factura exige CUF o número de autorización; un crédito exige fecha de pago | BD |
| CP3 | Cada línea cumple: neto = bruto − descuento, y cantidad base = (comprada + bonificada) × factor | BD |
| CP4 | La presentación y el factor deben ser los del producto de la línea | BD |
| CP5 | El total del documento debe ser la suma de los netos de las líneas | Vista |
| CP6 | Los lotes recibidos suman exactamente la cantidad de la línea, y su costo suma exactamente el neto | Vista |
| CP7 | El movimiento de stock debe coincidir con la recepción: tipo `COMPRA`, mismo lote, ubicación, cantidad y costo, y apuntar a esa línea | BD |
| CP8 | El lote debe ser del producto de la línea y no estar vencido al recibirlo | BD |
| CP9 | Si la vida útil mínima está configurada, el lote debe cumplirla, salvo excepción con motivo de un usuario autorizado | Vista |
| CP10 | La fecha del documento no es posterior a la recepción | Vista |
| CP11 | Compra confirmada o cancelada: no se edita, y sus líneas y recepciones tampoco; no se elimina ninguna | BD |
| CP12 | Una compra con mercadería recibida no se cancela | BD |
| CP13 | Un descuento global del proveedor se prorratea en las líneas antes de guardar, para que el costo de cada lote sea exacto | App |
| CP14 | Los ingresos `COMPRA` que no pasan por una línea de compra (saldos iniciales de otra época o errores) se listan en `v_ingreso_sin_compra` | Vista |

### Costos

| ID | Regla | Control |
|---|---|---|
| CT1 | El costo de una línea se guarda como total entero, nunca por unidad, para no perder centavos. La bonificación entra en las unidades que reparten el costo | BD |
| CT2 | El costo de cada lote es el costo total de sus entradas entre sus unidades (`v_costo_lote`): identificación específica por lote, coherente con FEFO | Vista |
| CT3 | El costo de lo vendido se obtiene por tramo de lote (`v_costo_venta_tramo`). El total del lote es exacto; el costo por tramo puede variar un centavo por redondeo | Vista |
| CT4 | Al confirmar, el último costo del producto con ese proveedor (`producto_proveedor`) se actualiza: neto entre unidades compradas y bonificadas, redondeo half-up, mínimo 1 centavo. Una línea sin costo no lo cambia, y una compra con fecha anterior al último costo registrado tampoco | BD |
| CT5 | Cada línea copia el último costo conocido de esa presentación. Si el nuevo difiere en más de la tolerancia (20 % inicial), la compra no se confirma salvo excepción con motivo | Vista |
| CT6 | Las presentaciones con precio vigente menor que el costo de la última compra se listan en `v_precio_bajo_costo` | Vista |
| CT7 | Los lotes con entradas pero sin costo se listan en `v_lote_sin_costo` | Vista |

El modelo no usa costo promedio por producto. Se eligió el costo por lote porque ya existe el lote y el FEFO decide cuál sale. Si la contabilidad exige promedio ponderado, se calcula como un reporte sobre `v_costo_lote`.

### Controlados

| ID | Regla | Control |
|---|---|---|
| AI1 | Solo un usuario con rol `REGENTE` registra una autorización | BD |
| AI2 | La autorización cubre solo productos con libro de control, con una cantidad en unidad base por producto | BD |
| AI3 | Una línea de un producto con libro debe referir un renglón de autorización de ese producto | Vista y BD |
| AI4 | La autorización debe estar vigente el día de la recepción (la fecha final es válida), no estar anulada y, si indica proveedor, ser de ese proveedor | Vista y BD |
| AI5 | Lo recibido con una autorización, bonificación incluida y sumando todas las compras, no supera lo autorizado | Vista |
| AI6 | La autorización no se edita ni se elimina; se anula, y no puede anularse si ya respalda una compra | BD |
| AI7 | Cada lote de un producto con libro tiene su asiento `INGRESO` y el libro conserva el número de la autorización como documento de referencia | Vista |

### Cadena de frío

| ID | Regla | Control |
|---|---|---|
| CF1 | La línea de un producto de cadena de frío registra la temperatura al recibir (décimas de °C) | Vista |
| CF2 | Si está fuera del rango configurado (inclusive en los límites), la mercadería no entra a una ubicación general: va a cuarentena para decidir | Vista |

### Pagos al proveedor

| ID | Regla | Control |
|---|---|---|
| PG1 | Solo se paga una compra confirmada, y la suma de pagos más créditos no supera el total | BD |
| PG2 | Un pago en efectivo exige un retiro o gasto de caja por el mismo monto, para que la caja cuadre | BD |
| PG3 | Los otros medios no tocan la caja y piden referencia si el medio la exige | BD |
| PG4 | Los pagos no se editan ni se eliminan | BD |
| PG5 | `v_compra_saldo` informa por compra el saldo y su situación: `PAGADA`, `POR_PAGAR`, `VENCIDA` o `CONTADO_SIN_PAGAR` | Vista |

### Devoluciones al proveedor

| ID | Regla | Control |
|---|---|---|
| DP1 | Se devuelve solo un lote recibido de ese proveedor mediante una compra confirmada | BD |
| DP2 | Si la devolución indica la compra, no se devuelve más de lo recibido de ese lote en ella, sumando devoluciones previas | BD |
| DP3 | El movimiento `DEVOLUCION_PROVEEDOR` coincide con la línea de devolución; el stock no queda negativo (S2 del 001) | BD |
| DP4 | El crédito exige indicar la compra, y reduce su saldo solo cuando la devolución se confirma; no puede dejarlo negativo | BD y Vista |
| DP5 | Un producto con libro necesita su asiento `DEVOLUCION_PROVEEDOR` con el documento (acta o nota) | Vista |
| DP6 | Los controlados y de cadena de frío en cuarentena salen solo por baja, ajuste o devolución al proveedor (004) | BD |
| DP7 | Una devolución confirmada o cancelada no se modifica; una con stock movido no se cancela | BD |

## Controles de la vista

`v_compra_descuadre` devuelve estos problemas para una compra confirmada. La aplicación confirma solo si no devuelve nada para ella.

| Problema | Cuándo aparece |
|---|---|
| `SIN_LINEAS` | La compra no tiene líneas |
| `TOTAL_DOCUMENTO_NO_COINCIDE` | El total del documento no es la suma de los netos |
| `FECHA_DOCUMENTO_FUTURA` | El documento es posterior a la recepción |
| `LOTES_NO_COINCIDEN_CON_LA_CANTIDAD` / `COSTO_DE_LOTES_NO_COINCIDE` | La recepción por lote no suma la cantidad o el costo de la línea |
| `LIBRO_FALTANTE` | Un lote de un producto con libro no tiene asiento `INGRESO` |
| `AUTORIZACION_FALTANTE`, `_VENCIDA`, `_DE_OTRO_PROVEEDOR`, `_EXCEDIDA` | Fallas de la autorización de ingreso |
| `TEMPERATURA_FALTANTE` | Un producto de cadena de frío sin temperatura |
| `FRIO_FUERA_DE_RANGO_EN_UBICACION_GENERAL` | Temperatura fuera de rango y mercadería en ubicación general |
| `VIDA_UTIL_INSUFICIENTE` | El lote vence antes del mínimo configurado y no hay excepción |
| `COSTO_FUERA_DE_TOLERANCIA` | El costo difiere del anterior más que la tolerancia y no hay excepción |

`v_devprov_descuadre` hace lo propio con las devoluciones: `SIN_LOTES`, `LIBRO_FALTANTE` y `CREDITO_SUPERA_EL_SALDO`.

## Decisiones tomadas por mí (por confirmar)

| Decisión | Alternativa |
|---|---|
| El efectivo pagado al proveedor sale siempre de la caja (PG2) | Permitir pagos en efectivo sin pasar por la caja, por ejemplo del dueño |
| Sin orden de compra: la compra nace al recibir la mercadería | Añadir `orden_compra` y recibir contra ella |
| Costo por lote, no promedio por producto | Promedio ponderado como reporte |
| Un lote solo se devuelve si entró por una compra confirmada. Un lote de saldo inicial no se puede devolver con este módulo | Permitir el origen `SALDO_INICIAL` con motivo |
| El documento es único por proveedor, tipo y número | Incluir la sucursal del proveedor o el CUF en la clave si hay numeraciones repetidas |
| Una compra confirmada no se anula; se corrige con devolución y compra nueva | Anulación total solo si ningún lote tuvo movimientos posteriores |
| Cambiar `config_compra` exige quién y cuándo, sin historial de versiones | Historial como `politica_receta_historial` |

## Pruebas

```
python pruebas/probar_006.py 001_catalogo_lotes.sql 002_promociones_fidelidad.sql 003_ventas_caja.sql 004_recetas_libros.sql 006_compras_proveedores.sql
```

135 comprobaciones, también con el 005 cargado. Cubren: configuración, autorizaciones, cabecera y líneas, recepción por lote, confirmación y bloqueo posterior, último costo y variaciones, vida útil, controlados con su libro, cadena de frío en los límites, pagos en cada medio, devoluciones con y sin compra, y las vistas de costo.

## Fuera de este bloque

- **Orden de compra y reposición sugerida** por stock mínimo y rotación.
- **Libro de compras del IVA** y el crédito fiscal.
- **Toma de inventario físico**, ajustes y actas de destrucción: ver el pendiente 6 del 004.
- **Permisos reales**: hoy `usuario.rol` es texto. Donde exige un rol (regente, supervisor), el esquema solo compara el nombre.
- **Reportes**: kardex valorizado, utilidad por producto, vencimientos y rotación.
