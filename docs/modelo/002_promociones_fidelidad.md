# Promociones, descuentos y puntos de fidelidad

Estado: borrador de diseño. Esquema: [002_promociones_fidelidad.sql](002_promociones_fidelidad.sql), que se aplica después del [001](001_catalogo_lotes.md). Todavía no está integrado en la aplicación.

## Valores iniciales

Los parámetros de puntos están en `programa_puntos`. Cada cambio crea una versión nueva; rige la última con `vigente_desde` anterior o igual a la venta. Para apagar el programa se crea una versión con `activo = 0`. Una versión y sus categorías y exclusiones se crean en una transacción y no se modifican después (la BD solo bloquea los cambios en `programa_puntos`).

| Parámetro | Valor inicial | Campo |
|---|---|---|
| Acumulación | 1 punto por cada Bs 10 netos pagados | `centavos_por_punto = 1000` |
| Categorías que acumulan | Solo `LIBRE` | `programa_categoria_acumula` |
| Valor al canjear | Bs 0,10 por punto | `valor_punto_centavos = 10` |
| Tope de canje | 50 % del subtotal elegible (confirmado; configurable) | `max_canje_pb = 5000` |
| El canje cubre productos que no acumulan | **No** (confirmado) | `canje_incluye_excluidos = 0` |
| Vencimiento | 365 días | `dias_vencimiento = 365` |
| Saldo negativo por devoluciones | Permitido | `permite_saldo_negativo = 1` |

Una línea es **elegible** si el cliente participa en el programa, su categoría figura en `programa_categoria_acumula`, no es antimicrobiano y no está en `programa_producto_excluido`. Por defecto solo son elegibles los productos de venta libre y varios; los controlados, los de receta y los antimicrobianos nunca acumulan ni reciben canje. La elegibilidad se guarda en cada línea de la venta (`elegible_puntos`) y la base de datos verifica que coincida con la configuración.

`canje_incluye_excluidos` queda configurable, pero con el valor 1 el canje afectaría a medicamentos restringidos; no debe activarse sin validación del regente farmacéutico y de un contador.

Cambiar `valor_punto_centavos` cambia también el valor de los puntos ya acumulados: el canje usa la versión vigente.

Los topes de descuento manual (`tope_descuento_rol`) no tienen valores iniciales. Un rol sin fila tiene un tope de **0 %**: cualquier descuento manual requiere la autorización de un usuario cuyo rol tenga `puede_autorizar` y un tope suficiente, y que no sea quien lo aplica. La base de datos lo verifica en `003`.

## Promociones

| Tipo | Fase | Beneficio | Alcance |
|---|---|---|---|
| `PORCENTAJE` | 1 | Porcentaje | Producto, presentación, laboratorio, categoría o lote |
| `MONTO_FIJO` | 1 | Monto por unidad de la presentación | Presentación |
| `VENCIMIENTO_LOTE` | 1 | Porcentaje, o monto por unidad base | Lote |
| `NXM` | 2 | Lleva N, paga M | Según `promocion_alcance` |
| `COMBO` | 2 | Precio del conjunto | Un `grupo` y `cantidad` por componente |

El esquema admite los tipos de Fase 2, pero la aplicación no permite activarlos en Fase 1. Las condiciones (cantidad mínima, fechas, solo clientes) son columnas de `promocion`; reemplazan las tablas separadas de condición y beneficio de la propuesta preliminar.

- `cantidad_minima` se cuenta en unidades de la presentación vendida.
- Un descuento nunca supera el importe al que se aplica.
- En `VENCIMIENTO_LOTE` con monto, el monto es por unidad base, porque un tramo de lote puede no completar una presentación.
- El descuento por vencimiento no permite vender un lote vencido o bloqueado.
- Una promoción usada no cambia sus condiciones; se desactiva o se cierra con `vigente_hasta`.

## Combinación y orden de cálculo

1. Precio bruto de cada línea con el precio vigente de la presentación.
2. Asignación de lotes con FEFO. Si una línea usa varios lotes, se divide en tramos.
3. En cada tramo se elige **una** promoción: la de mayor beneficio. Si empatan, la de menor `id`. Tramos distintos pueden recibir promociones distintas.
4. Un descuento manual no se suma a una promoción. Sin autorización, si hay una promoción, gana el mayor beneficio. Con autorización, prevalece el manual y reemplaza las promociones de la línea. Un descuento "al total" se guarda repartido por línea; si reemplaza promociones, lo hace en todas las líneas.
5. El descuento manual requiere motivo. Si supera el tope del rol (0 % si no hay configuración), lo autoriza otro usuario cuyo rol tenga `puede_autorizar` y un tope suficiente.
6. El canje de puntos se aplica al final, solo sobre el subtotal elegible.
7. Los puntos ganados se calculan sobre lo pagado en los productos elegibles.

Si el manual reemplaza promociones, las descartadas no se guardan en `descuento_aplicado`.

### Redondeo y reparto

- Montos en centavos. Los porcentajes se redondean HALF-UP en cada tramo.
- `montoDescuento` de una línea es la suma de los descuentos de sus tramos.
- Un descuento manual "al total" se reparte entre todas las líneas en proporción a su neto y se guarda como un descuento manual por línea. Así reduce el neto de cada línea y la base de los puntos. La base de datos solo acepta descuentos manuales por línea.
- El canje se reparte solo entre las líneas elegibles, en proporción a su neto. Se guarda en `venta_detalle.canje_asignado_centavos`.
- Los centavos sobrantes van a los mayores restos; si empatan, a la primera línea.

### Canje

```
neto_elegible  = suma del neto (después de promociones y descuentos manuales) de las líneas elegibles
tope_centavos  = piso(neto_elegible × max_canje_pb / 10000)
puntos_máximos = mínimo(disponibles, piso(tope_centavos / valor_punto_centavos))
```

El canje no puede superar este tope ni recaer en líneas no elegibles. Con un tope del 100 % una venta de solo productos elegibles podría quedar en cero; no se debe habilitar sin validar cómo se factura.

### Acumulación

`puntos = piso(base_elegible / centavos_por_punto)`, una vez por venta y no por línea. Los restos no pasan a otra venta. `base_elegible` es el neto de las líneas elegibles menos el canje que recayó en ellas.

### Ejemplo

| Línea | Bruto | Promoción | Neto | Canje | Pagado |
|---|---|---|---|---|---|
| A (venta libre) | 50,00 | -5,00 | 45,00 | -20,00 | 25,00 |
| B (bajo receta) | 60,00 | — | 60,00 | 0,00 | 60,00 |
| Total | 110,00 | -5,00 | 105,00 | -20,00 | **85,00** |

El neto elegible es el de A (Bs 45), así que el tope es Bs 22,50. El cliente canjea 200 puntos (Bs 20). Solo A acumula: piso(25,00 / 10) = **2 puntos**.

## Puntos: historial y FIFO

- `movimiento_puntos` guarda créditos (positivos) y débitos (negativos).
- `asignacion_puntos` indica qué crédito consume cada débito.
- **Saldo contable:** suma de movimientos. Puede incluir puntos vencidos aún sin procesar.
- **Disponible:** restante de créditos no vencidos menos débitos pendientes. Es el que se muestra para canjear; si es negativo, se muestra la deuda.

| Operación | Regla |
|---|---|
| Acumulación | `vence_el` = fecha local de la venta + `dias_vencimiento`. Válido hasta ese día inclusive |
| Canje | Consume créditos no vencidos, del más antiguo al más nuevo |
| Crédito nuevo con deuda | Primero cubre los débitos pendientes, del más antiguo al más nuevo |
| Vencimiento | Débito por el restante de un crédito vencido, asignado a ese crédito |
| Reversión | Consume primero el crédito de la venta original, después otros no vencidos en FIFO; lo que falte queda como deuda |
| Ajuste | Requiere motivo y permiso. Se asigna igual que un crédito o un canje |

La cuenta se procesa en una transacción `BEGIN IMMEDIATE`: primero se registran los vencimientos pendientes y después la operación, junto con sus asignaciones. Cada movimiento usa una `clave_operacion` estable ante reintentos.

El orden FIFO es por `fecha_hora` e `id`. Si cambia `dias_vencimiento`, los créditos existentes conservan su fecha.

## Devoluciones y anulaciones

Se procesan en este orden, en una transacción:

1. **Restituir los puntos canjeados** (`RESTITUCION_CANJE`), en proporción a lo devuelto de las líneas elegibles.
2. **Revertir los puntos ganados** (`REVERSO_ACUMULACION`). Restituir primero evita crear una deuda que no corresponde.

Cálculos, usando acumulados para que varias devoluciones parciales no arrastren errores de redondeo:

```
restituidos_en_total = piso(puntos_canjeados × neto_elegible_devuelto / neto_elegible_original)
restituir_ahora      = restituidos_en_total - ya_restituidos

puntos_que_se_conservan = piso(base_elegible_restante / centavos_por_punto)
revertir_ahora          = puntos_originales - ya_revertidos - puntos_que_se_conservan

reembolso = neto_devuelto_antes_del_canje_ahora - valor de restituir_ahora
```

La reversión usa la versión del programa guardada en `acumulacion_venta`. La restitución usa el valor por punto del canje original. En una devolución total se restituyen todos los puntos canjeados.

Ejemplo: si se devuelve B (sin canje), no se restituye ningún punto, se reembolsan Bs 60,00 y no se revierten puntos ganados, porque B no acumulaba. Si se devuelve A completo, se restituyen los 200 puntos (Bs 20,00), se reembolsan Bs 25,00 (45,00 menos 20,00) y se revierten los 2 puntos ganados.

- Los puntos restituidos conservan el vencimiento original de los créditos consumidos (confirmado), con un crédito por cada fecha. Si esa fecha ya pasó, vencen en el siguiente proceso de vencimientos.
- Con `permite_saldo_negativo = 1`, la cuenta puede quedar en deuda y se cubre con las próximas acumulaciones. Mientras tanto no puede canjear.
- Con `permite_saldo_negativo = 0`, se descuenta del reembolso el valor de los puntos no recuperables (**propuesta por confirmar**).
- El stock devuelto sigue la regla S12 del 001.

## Factura SIAT

La base de datos guarda los descuentos por origen; el adaptador SIAT los convierte a los campos de la factura. Así un cambio de anexo no obliga a cambiar el modelo.

| Descuento interno | Campo previsto |
|---|---|
| Promoción por línea o tramo | `montoDescuento` |
| Manual por línea | `montoDescuento` |
| Bonificación (Fase 2) | Repartida en `montoDescuento` entre las líneas participantes |
| Manual "al total" | `montoDescuento`, repartido por línea |
| Canje de puntos | `descuentoAdicional` |

No se emiten ítems con precio 0. Un regalo conserva su precio, y la bonificación se reparte para que las líneas participantes no queden en cero. Si un caso no permite ese reparto, la promoción no se habilita. Cada unidad entregada descuenta stock por lote. El canje no usa `montoGiftCard`.

### Verificado en páginas del SIAT (consultadas el 2026-12-01)

- [Factura de Compra y Venta](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/archivos-xml-xsd-de-facturas-electronicas/factura-de-compra-y-venta): `subTotal` = (cantidad × precio unitario) − descuento. `montoDescuento` es el descuento de un ítem y va nulo si no aplica. `descuentoAdicional` es un monto adicional al descuento por ítem.
- [Algoritmo de redondeo](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/algoritmos-utilizados/algoritmo-de-redondeo): dos decimales, HALF-UP. Se revisó solo una parte de la página.
- [Factura Compra Venta Bonificaciones](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/archivos-xml-xsd-de-facturas-electronicas/factura-compra-venta-bonificaciones): existe como documento sector aparte (código 35) y su `subTotal` indica "Permite Cero". Habla de descuento total en algunos productos. No explica puntos ni precio unitario 0.

### Pendiente antes de programar la facturación

- Fórmulas de `montoTotal` y `montoTotalSujetoIva`: no aparecen en las páginas revisadas.
- Si el canje de puntos puede tratarse fiscalmente como descuento: confirmar con un contador.
- Si las bonificaciones de Fase 2 deben usar el documento sector 35.
- **IVA Transparente:** un resumen de búsqueda sobre un [artículo de GoSocket](https://gosocket.net/centro-de-recursos/bolivia-el-sin-publica-el-anexo-tecnico-definitivo-para-la-implementacion-del-iva-transparente/) indica campos nuevos y renombrados en los totales. No se pudo abrir el artículo ni se verificó en una fuente oficial. Revisar el anexo vigente y su fecha de aplicación.

## Qué controla la base de datos

| Control en la BD | Pendiente en la aplicación (Rust) |
|---|---|
| Campos de beneficio coherentes con el tipo | Elegir la mejor promoción y validar vigencia, alcance y cantidad |
| Lote obligatorio en vencimiento; presentación en monto fijo | Bloquear la activación de Fase 2 |
| No sumar manual y promoción, ni dos en el mismo tramo | Topes por rol y autorización |
| Un registro de canje por venta | Tope de canje y correspondencia entre el movimiento y el descuento |
| Motivo en descuento manual y ajuste de puntos | Permisos |
| Un `CANJE` no supera lo disponible | Crear las asignaciones en orden FIFO |
| Asignaciones dentro de la misma cuenta y sin excederse | Vencimientos, deuda, reversión y restitución |
| Historiales sin edición ni borrado | Que el vencimiento solo use créditos ya vencidos |
| Condiciones de una promoción usada | Proteger sus filas de `promocion_alcance` |

## Privacidad

El programa de puntos usa los datos del cliente y los montos de sus ventas. No muestra recetas ni datos de salud. La inscripción requiere aceptación (`acepta_programa`).

## Por confirmar

Confirmado por el usuario el 2026-12-01: tope de canje del 50 % (configurable), canje solo sobre productos elegibles, tope manual de 0 % por rol sin configuración con autorización superior, y vencimiento original en los puntos restituidos.

Pendiente:
1. Topes de descuento manual de cada rol.
2. Restricciones en Bolivia para promocionar o bonificar medicamentos: no se investigaron.

Las referencias a ventas se validan con triggers en [003](003_ventas_caja.md).
