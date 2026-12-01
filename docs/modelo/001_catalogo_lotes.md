# Catálogo, presentaciones y lotes

Estado: borrador de diseño. Esquema: [001_catalogo_lotes.sql](001_catalogo_lotes.sql). Todavía no está integrado en la aplicación.

Contexto: farmacias de Bolivia, una sucursal, producto comercializable, venta fraccionada y medicamentos controlados.

## Tablas

```
laboratorio ─< producto >─ forma_farmaceutica
categoria_control ─< producto
producto >─ producto_principio_activo ─< principio_activo
producto ─< presentacion ─< codigo_barras
                presentacion ─< precio_presentacion
producto ─< lote ─< lote_estado_historial
lote ─< existencia >─ ubicacion
lote ─< movimiento_stock >─ ubicacion
```

| Tabla | Contenido |
|---|---|
| `producto` | Artículo comercial: un registro por combinación de nombre, concentración, forma y laboratorio |
| `presentacion` | Forma de comprar o vender el producto y su equivalencia en unidades base |
| `precio_presentacion` | Historial de precios por presentación |
| `lote` | Número, vencimiento y estado |
| `existencia` | Saldo por lote y ubicación |
| `movimiento_stock` | Historial de entradas y salidas |

## Reglas

La columna "Control" indica dónde se hace cumplir: **BD** (el esquema) o **App** (casos de uso en Rust, pendientes).

### Catálogo

| ID | Regla | Control |
|---|---|---|
| C1 | `codigo_interno` es único | BD |
| C2 | Los medicamentos manejan lote y vencimiento | BD |
| C3 | Un medicamento tiene al menos un principio activo, laboratorio y forma farmacéutica | App |
| C4 | Los productos, presentaciones y laboratorios se desactivan; no se borran | App |
| C5 | La unidad base no cambia si el producto tiene lotes | BD |
| C6 | La edición usa `version`: si otro usuario cambió el registro, se rechaza | App |
| C7 | La categoría de control define receta, retención y libro. `es_antimicrobiano` es un atributo aparte | App |
| C8 | Cambiar la categoría de control requiere permiso especial y auditoría | App |
| C9 | Compartir principio activo sirve para buscar, no autoriza una sustitución | App |

### Presentaciones y precios

| ID | Regla | Control |
|---|---|---|
| P1 | Cada producto tiene una presentación base activa con factor 1. Se crea junto con el producto | App (BD impide dos) |
| P2 | Factor y producto no cambian; si cambia el empaque, se crea otra presentación | BD |
| P3 | Cantidad en unidad base = cantidad de la presentación × factor | App |
| P4 | Un código de barras pertenece a una sola presentación; una presentación puede tener varios | BD |
| P5 | Cada presentación tiene su propio precio. No se calcula multiplicando el de la unidad | App |
| P6 | El precio vigente es el último con `vigente_desde` anterior o igual al momento de la venta | App |
| P7 | Un cambio de precio agrega una fila. La venta guarda precio, nombre y factor usados | App |
| P8 | No se vende una presentación inactiva, sin `se_vende` o sin precio vigente | App |

Abrir una caja no genera un movimiento: el stock ya está en unidades base. El sistema no distingue cuántas cajas siguen cerradas.

Ejemplo: tableta (1), blíster (10) y caja (100). Con 250 tabletas, vender 1 caja y 3 blísteres descuenta 130 y deja 120.

### Lotes

| ID | Regla | Control |
|---|---|---|
| L1 | El número de lote es único por producto, sin distinguir mayúsculas, excepto lotes anulados | BD |
| L2 | Si el número ya existe con el mismo vencimiento, se reutiliza. Con otro vencimiento, se detiene para revisión | App (BD impide duplicar) |
| L3 | Un lote con movimientos no cambia de producto, número ni vencimiento | BD |
| L4 | Para corregirlo: dejar saldo en cero con `AJUSTE`, anular y registrar el lote correcto, en una transacción | App (BD exige saldo cero) |
| L5 | Un lote anulado no se reactiva ni admite movimientos | BD |
| L6 | Todo cambio de estado registra motivo y usuario en el historial, en la misma transacción | App |
| L7 | "Vencido" y "por vencer" se calculan con la fecha; no son estados guardados | App |
| L8 | Sin manejo de lote se usa el número `S/L`. Si ese producto maneja vencimiento, se necesita otro identificador por cada fecha | App |

Estados:

```
DISPONIBLE <──> CUARENTENA ──> RETIRADO
     └──────────────────────────^
RETIRADO ──> CUARENTENA        (solo con permiso especial)
cualquiera ──> ANULADO         (error de registro, saldo cero)
```

La base de datos solo controla las reglas de `ANULADO`. Las demás transiciones las controla la aplicación.

### Stock

| ID | Regla | Control |
|---|---|---|
| S1 | El stock cambia solo mediante movimientos. `existencia` no se escribe desde la aplicación | App; el trigger actualiza el saldo |
| S2 | No hay saldo negativo | BD |
| S3 | Los movimientos no se editan ni eliminan; se corrigen con otro movimiento | BD |
| S4 | `clave_operacion` es única y se conserva al reintentar. Una operación con varios movimientos usa una clave distinta y estable por movimiento | BD y App |
| S5 | `AJUSTE` y `BAJA_DANO` exigen motivo | BD |
| S6 | No se vende un lote vencido, no disponible, ni desde una ubicación sin venta | BD |
| S7 | FEFO: vence primero, sale primero. Una línea puede usar varios lotes | App |
| S8 | La selección FEFO y el descuento ocurren en una transacción de escritura (`BEGIN IMMEDIATE`) | App |
| S9 | Si el stock no alcanza, se rechaza la operación completa | App |
| S10 | Elegir un lote distinto al de FEFO requiere permiso y motivo | App |
| S11 | Un traslado son dos movimientos del mismo lote, de igual cantidad y signo opuesto, en una transacción | App |
| S12 | Una devolución física entra a una ubicación sin venta hasta su revisión. Así no se bloquea todo el lote | App |
| S13 | El lote vendido debe corresponder al producto de la línea de venta | App |

### Alertas

- **Por vencer:** saldo mayor que cero y vencimiento entre hoy y hoy + `dias_alerta_venc`.
- **Vencido con saldo:** se muestra hasta registrar su baja.
- **Stock mínimo:** la suma vendible (disponible, no vencida y en ubicación de venta) es menor o igual que `stock_minimo`. Incluye los productos sin existencias.

## Laboratorio, línea y proveedor

```
laboratorio ─< linea ─< producto (linea_id opcional)
laboratorio ─< producto
proveedor ─< producto_proveedor >─ producto
proveedor >── laboratorio (opcional, cuando el fabricante vende directo)
```

| Regla | Control |
|---|---|
| El laboratorio fabrica y el proveedor (droguería o distribuidor) vende; son entidades distintas | Diseño |
| La línea es una agrupación comercial opcional de un laboratorio (por ejemplo, línea pediátrica) para reportes y metas; `producto.linea_id` es nulo si no aplica | BD |
| La línea del producto debe pertenecer a su laboratorio; una línea con productos no cambia de laboratorio | BD |
| El nombre de la línea es único dentro de un laboratorio | BD |
| Si el fabricante vende directo, se crea un proveedor que apunta a su laboratorio; no se duplican datos, y un laboratorio tiene como máximo un proveedor propio | BD |
| El NIT del proveedor, si existe, es único | BD |
| Un producto puede tener varios proveedores y un proveedor, muchos productos | BD |
| `producto_proveedor` guarda el código del proveedor (único por proveedor), la presentación en que se compra y el último costo con su fecha; el costo de referencia exige presentación y fecha | BD |
| La presentación de `producto_proveedor` debe ser del mismo producto | BD |
| El costo real de cada compra se registra en el módulo de compras ([006](006_compras_proveedores.md)); al confirmar una compra se actualiza el último costo de esta tabla | BD (006) |

## Supuestos por confirmar

| Supuesto | Quién lo confirma |
|---|---|
| Un lote se puede vender hasta su fecha de vencimiento, inclusive | Regente farmacéutico |
| Si el envase indica solo mes y año, se registra el último día del mes | Regente farmacéutico |
| Categorías de control y sus requisitos; tratamiento de antimicrobianos | Regente farmacéutico / AGEMED |
| Qué productos se pueden fraccionar y qué datos deben acompañar lo entregado | Regente farmacéutico / AGEMED |
| Si se aceptan devoluciones de medicamentos | Regente farmacéutico |
| Datos de producto que exige SIAT (actividad, código del SIN, unidad de medida) y su relación con cada presentación | Documentación técnica vigente del SIN |

## Fuera de este bloque

- **Compras y recepción:** módulo [006](006_compras_proveedores.md). `costo_total_centavos` guarda el costo total de la entrada, sin dividirlo por unidad, para no perder centavos. El costo se lleva por lote.
- **Ventas y caja:** líneas de venta y asignación de lotes.
- **Recetas y libros de control.**
- **Usuarios, permisos y auditoría general:** aquí `usuario` es solo un mínimo.
- **Facturación SIAT.**
- **Conteos de inventario.**
