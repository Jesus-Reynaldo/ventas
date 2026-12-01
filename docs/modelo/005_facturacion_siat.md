# Facturación electrónica SIAT

Estado: borrador de diseño. Esquema: [005_facturacion_siat.sql](005_facturacion_siat.sql), que se aplica después del 001 al 004. Todavía no está integrado en la aplicación.

Alcance: documento sector **Compra y Venta (1)**, **Nota Crédito-Débito (24)** y **Nota Crédito-Débito Descuento (47)**, modalidad **Computarizada en Línea** o **Electrónica en Línea**. No cubre la autorización del sistema como proveedor ante el SIN ni las pruebas de certificación (fases 1 a 3), que son un trámite aparte.

## Qué se verificó y qué no

**Leído en páginas y documentos oficiales del SIN** (consultados el 2026-12-01; los enlaces están al final):

| Tema | Dato |
|---|---|
| Sucursal y punto de venta | Casa matriz = sucursal 0; punto de venta 0 si no se usa; los puntos de venta 1..n se registran por servicio web |
| CUIS | Vigencia de 365 días; se puede renovar desde el quinto día anterior; al renovar hay que pedir un CUFD nuevo |
| CUFD | 24 horas; se pide a diario. Con corte de internet su validez se extiende hasta 72 horas; en zonas sin conexión, hasta 15 días si se registra el evento |
| Ambiente y modalidad | Producción 1, pruebas y piloto 2; electrónica en línea 1, computarizada en línea 2 |
| Firma | Obligatoria en la modalidad electrónica |
| Catálogos | Se sincronizan a diario; la factura usa actividades, productos y servicios, unidades de medida, leyendas, métodos de pago, tipos de documento, motivos de anulación y eventos |
| Campos de la factura | Cabecera y detalle completos, con `codigoDocumentoSector = 1` |
| `subTotal` | `cantidad × precioUnitario − montoDescuento` |
| Redondeo | Dos decimales, HALF-UP |
| Estados de recepción | 901 pendiente, 904 observado, 908 validado |
| Envío fuera de línea | Paquetes de hasta 500 facturas; masivo, hasta 1000 |
| Plazos | Facturas fuera de línea: 48 horas tras restablecer la conexión. Facturas por contingencia manuales: 72 horas. Evento significativo: 48 horas tras terminar |
| Anulación | Hasta el día 9 del mes siguiente a la emisión; la reversión solo una vez y en el mismo plazo |
| Notas | Sector 24 y 47; el efectivo es el 13 % del monto devuelto |

**El CUF** se reprodujo con el ejemplo oficial: `pruebas/cuf.py` genera exactamente `8727F63A15F8976591FDDE5B387C5D015A29E06A1A19E23EF34124CD`. La página de Módulo 11 enumera los campos distinto a la de CUF (omite el punto de venta); seguí la de CUF, pero hay que confirmarlo en el ambiente de pruebas.

**No figura en las páginas leídas** (decisiones abiertas):

1. **Fórmulas de `montoTotal`, `montoTotalSujetoIva` y de cómo entra `descuentoAdicional`.** Solo está la de `subTotal`. Se aplicó `montoTotal = Σ subTotal − descuentoAdicional` y `montoTotalSujetoIva = montoTotal − montoGiftCard`; son supuestos y deben validarse en el ambiente piloto.
2. **Numeración de factura:** solo consta que es un número de 10 dígitos dentro del CUF. Se exige unicidad por punto de venta y sector.
3. **URLs de los servicios web (WSDL).** No se encontraron.
4. **Cuándo corresponde una nota de crédito-débito en lugar de anular.** Solo se sabe que la anulación vence el día 9 del mes siguiente.
5. **Qué hacer con una factura observada (904).** La página solo recomienda verificar con `verificacionEstadoFactura`.
6. **IVA Transparente / SIAT v3:** un resumen de búsqueda de GoSocket indica campos nuevos o renombrados en los totales, pero no pude abrirlo (devuelve 403) y no aparece en las páginas oficiales de versionamiento de 2025 y 2026 que se leyeron. No se verificó. Antes de programar hay que revisar el anexo técnico vigente.
7. **Documento sector específico para farmacias:** no se encontró; el catálogo incluye "Factura Hospitales Clínicas" pero no es de farmacias.
8. **Cliente sin documento (consumidor final)** y los códigos de excepción: no quedó claro. El esquema guarda `codigo_excepcion`, pero no define la regla.
9. **Método de pago mixto:** la factura lleva un solo código. `metodo_pago_combinacion` permite mapear dos medios a un código, pero los códigos reales del catálogo deben confirmarse.
10. **Formato exacto del token:** `apikey` con el prefijo `TokenApi ` aparece en un ejemplo de la página según su resumen; probar ese primero.

## Arquitectura

```
Venta (003/004) ── transacción local ──> documento_fiscal GENERADA + XML + CUF
                                              │  outbox (siat_envio)
                                              ▼
                             SIN: recepcionFactura → 908 validada / 904 observada
                                              │
                         sin conexión: evento significativo + CUFD de contingencia
                                              │
                                paquetes de hasta 500 → validación
```

- **La venta no depende de la red.** La factura se genera con su CUF dentro de la misma transacción de la venta, y el envío al SIN se hace por una cola con reintentos.
- **Entregar la factura al cliente:** el XML firmado o válido y el código QR se entregan cuando el SIN responde 908, o como factura fuera de línea si no hay conexión. Hay que decidir cómo se muestra "pendiente" en caja.
- **Rechazo (904):** la factura queda `OBSERVADA`, la venta no se revierte y se emite otra con número nuevo. Si el SIN lo permite así no está confirmado; la alternativa es esperar la respuesta antes de confirmar la venta, lo que bloquea la caja ante una caída de red. Mi recomendación es la primera, con revisión en el piloto.
- **Secretos:** el token delegado y el certificado se guardan en el almacén seguro del sistema operativo. La base de datos guarda solo su referencia.
- **Datos de tarjeta:** solo se guarda el número ofuscado que pide la factura (cuatro dígitos, ocho ceros y cuatro dígitos); la base rechaza uno completo.

## Tablas

| Tabla | Contenido |
|---|---|
| `config_fiscal` | NIT, ambiente, modalidad, código de sistema, referencias de secretos, plazos y modo `FISCAL` o `SIN_FACTURA`. Cada cambio es una versión nueva |
| `sucursal_fiscal`, `punto_venta_fiscal` | Código de sucursal (0 = casa matriz), código de punto de venta y su estado de registro |
| `siat_cuis`, `siat_cufd` | Códigos obtenidos, con su vigencia |
| `siat_catalogo`, `siat_sincronizacion` | Catálogos del SIN y registro de sincronizaciones |
| `producto_siat`, `presentacion_siat`, `tipo_documento_siat`, `metodo_pago_combinacion` | Mapeo del sistema a códigos del SIN, validados contra el catálogo |
| `documento_fiscal`, `_detalle`, `_xml`, `nota_credito_debito` | Facturas y notas |
| `siat_evento`, `siat_paquete`, `siat_paquete_documento` | Contingencia y paquetes |
| `siat_anulacion`, `siat_reversion` | Anulaciones y su reversión |
| `siat_envio` | Cola de envíos con reintentos |
| `venta_sin_factura` | Ventas en modo `SIN_FACTURA` |

La configuración es única por contribuyente y no por sucursal: una instalación atiende una sucursal. Con varias sucursales, `sucursal_fiscal` y `punto_venta_fiscal` ya distinguen sus códigos.

## Mapeo exacto de descuentos y canjes

Los descuentos se guardan por origen en el 002 y el 003. La factura los traduce así:

| Concepto interno | Campo SIAT | Cálculo |
|---|---|---|
| Promoción por línea o tramo de lote | `montoDescuento` de la línea | Suma de los descuentos de esa línea |
| Descuento manual (incluido el "al total", ya repartido por línea) | `montoDescuento` de la línea | Ídem |
| Canje de puntos | `descuentoAdicional` (cabecera) | Monto canjeado |
| Bonificación (Fase 2) | `montoDescuento`, repartido entre las líneas participantes | Sin líneas con precio cero |
| Gift card | No se usa (`montoGiftCard = 0`) | — |

Ejemplo (el de los documentos 002 y 003):

| Línea | cantidad × precio | montoDescuento | subTotal |
|---|---|---|---|
| A | 2 × 25,00 | 5,00 | 45,00 |
| B | 1 × 60,00 | 0,00 | 60,00 |

`descuentoAdicional` = 20,00 por el canje; `montoTotal` = 105,00 − 20,00 = **85,00**, igual al total de la venta. Ninguna línea tiene precio ni subtotal en cero.

El canje se reparte internamente entre las líneas elegibles (002) para calcular puntos y devoluciones, pero **no** aparece en el detalle de la factura: va solo en `descuentoAdicional`.

`v_venta_descuadre` verifica estas equivalencias antes de confirmar la venta: total, descuento adicional, suma de subtotales, descuento por línea, códigos del SIN y método de pago. Para las notas de crédito-débito, el SIN define `montoDescuentoCreditoDebito` como un prorrateo del descuento adicional de la factura original, sin dar la fórmula; no se verifica.

**Diferencia con la devolución de puntos (002):** al devolver, los puntos canjeados se restituyen en proporción al neto elegible devuelto, pero la nota fiscal prorratea el descuento adicional según el SIN. Pueden diferir; hay que confirmar con el SIN o un contador qué criterio vale para la nota.

## Códigos del SIN

- **Actividad y producto:** cada producto activo necesita `codigo_actividad` y `codigo_producto_sin`, validados contra el catálogo `PRODUCTOS_SERVICIOS` sincronizado para esa actividad. Los valores reales salen del catálogo; el sistema no inventa ninguno.
- **Unidad de medida:** cada presentación vendible se mapea a una unidad del catálogo.
- **Tipo de documento del cliente y método de pago:** se mapean con `tipo_documento_siat` y `medio_pago.codigo_siat`.
- **Código del producto en la factura:** `producto.codigo_interno`.
- **Preparación:** `v_fiscal_preparacion` lista lo que falta antes de vender en modo `FISCAL`: configuración, punto de venta registrado, CUIS y CUFD vigentes, catálogos sincronizados en las últimas 24 horas, y productos, presentaciones o medios de pago sin código.

## Contingencia

1. Al perder la conexión se abre un `siat_evento` con el código del catálogo y el CUFD vigente.
2. Las facturas se emiten fuera de línea (`tipo_emision = 2`) con ese CUFD, hasta 72 horas después de su vencimiento; la base rechaza una emisión posterior.
3. Al volver la conexión: se cierra el evento, se pide un CUFD nuevo, se registra el evento (hasta 48 horas), y se envían los paquetes de hasta 500 facturas, que luego se validan.
4. `v_siat_alertas` señala eventos sin registrar, facturas fuera de línea sin enviar, eventos abiertos más de 72 horas y CUIS por vencer. Los plazos salen de `config_fiscal`.

No se modelan todavía la contingencia manual con facturas en papel ni el CAFC más allá de guardar su código en la factura y en el paquete.

## Anulación, reversión y notas

- La anulación solo se pide sobre una factura `VALIDADA`, con un motivo del catálogo y hasta el día 9 del mes siguiente. Al confirmarse, la factura pasa a `ANULADA`.
- La reversión se puede pedir una sola vez, en el mismo plazo; una factura revertida no puede anularse de nuevo.
- Una devolución parcial usa una **nota de crédito-débito** (sector 24, o 47 si hubo descuento adicional), sobre una factura validada de la misma venta. El efectivo se calcula con `tasa_credito_debito_pb` (13 %), con redondeo HALF-UP.
- Cuándo se debe anular y cuándo emitir una nota no está en las fuentes leídas. La aplicación debe dejar que el regente o el contador lo decida.
- La anulación de una venta (003) debe terminar con la factura anulada o con su nota; la aplicación debe vigilarlo, porque la base no lo cruza todavía.

## Modos de facturación

| Situación | Comportamiento |
|---|---|
| Sin configuración fiscal a la fecha de la venta | `SIN_CONFIGURACION_FISCAL`: no se confirma la venta |
| Modo `FISCAL` | La venta exige su factura activa (`MODO_FISCAL_SIN_FACTURA`); no puede registrarse como sin factura |
| Modo `SIN_FACTURA` | La venta exige `venta_sin_factura`, con motivo, y solo es posible si la configuración está en ese modo |
| Cambio de modo | Nueva versión de `config_fiscal` por un administrador; no hay cambio automático |

La nota de venta usa `venta.numero` y debe imprimirse con la leyenda "No válido como factura".

## Reglas

La columna "Control" indica: **BD** (esquema), **Vista** (`v_venta_descuadre` u otras vistas de control) o **App** (por programar).

| ID | Regla | Control |
|---|---|---|
| F1 | La configuración en modo `FISCAL` exige NIT, razón social, ambiente, modalidad, sistema y referencia del token; la electrónica, también del certificado | BD |
| F2 | La configuración no se edita ni se elimina | BD |
| F3 | La factura usa un CUFD del mismo punto de venta, vigente a la fecha de emisión; con emisión fuera de línea, hasta 72 horas después | BD |
| F4 | Un CUIS vigente por punto de venta; los CUFD y los documentos no se editan ni eliminan, salvo el estado y la respuesta del documento | BD |
| F5 | Una venta tiene una sola factura activa; una observada permite emitir otra | BD |
| F6 | El número es único por punto de venta y sector | BD |
| F7 | Estados permitidos de un documento: GENERADA → PENDIENTE, VALIDADA u OBSERVADA; PENDIENTE → VALIDADA u OBSERVADA; VALIDADA ⇄ ANULADA con anulación o reversión confirmada | BD |
| F8 | `VALIDADA` requiere el código 908 y `OBSERVADA` el 904 | BD |
| F9 | El detalle y el XML se cargan solo mientras el documento está `GENERADA`; el subtotal de cada línea cumple la fórmula del SIN | BD |
| F10 | El detalle, los totales y los códigos coinciden con la venta | Vista |
| F11 | Los códigos del SIN de productos, unidades, documentos y métodos de pago existen en el catálogo sincronizado | BD |
| F12 | La emisión fuera de línea exige un evento; un paquete tiene hasta 500 facturas de la misma contingencia | BD |
| F13 | Una anulación o reversión se pide hasta el día 9 del mes siguiente, con motivo del catálogo; la reversión, una sola vez | BD |
| F14 | El efectivo de la nota es la tasa configurada sobre el monto devuelto, HALF-UP | BD |
| F15 | El envío al SIN usa una cola con reintentos y no duplica pendientes | BD |
| F16 | El número de tarjeta se guarda ofuscado | BD |
| F17 | Cómo se cierra un evento, se arma un paquete, se valida y se reintenta, y la generación del XML, su firma y el código QR | App |
| F18 | Los plazos y vencimientos se vigilan con `v_siat_alertas` | Vista |

## Pruebas

`pruebas/probar_005.py` cubre 132 comprobaciones, incluidos el CUF contra el ejemplo oficial, la configuración, CUIS y CUFD, el mapeo de descuentos y canjes, los métodos de pago, la contingencia hasta las 72 horas, los paquetes de 500, la anulación y la reversión en los límites del plazo, las notas con el efectivo del 13 %, el modo sin factura y las alertas. Los códigos del SIN que usan son de prueba.

Para ejecutarlas, desde `docs/modelo`:

```
python pruebas/probar_005.py 001_catalogo_lotes.sql 002_promociones_fidelidad.sql 003_ventas_caja.sql 004_recetas_libros.sql 005_facturacion_siat.sql
```

Con el 005 cargado, las pruebas del 003 y el 004 devuelven `SIN_CONFIGURACION_FISCAL`, porque no definen una configuración fiscal. Es el bloqueo esperado.

Lo probado es el esquema. No se probó la comunicación con el SIN ni el XML, que requieren el ambiente piloto.

## Pendiente

1. Confirmar en el piloto las fórmulas de totales y la numeración.
2. Revisar el anexo técnico vigente por si IVA Transparente cambia los totales.
3. Obtener los WSDL y confirmar el formato del token.
4. Definir cómo se factura a un consumidor final y a un cliente sin documento.
5. Confirmar con el SIN o un contador cuándo corresponde anular o emitir una nota, y cómo se prorratea el descuento adicional.
6. Definir qué pasa con una factura observada, y cómo lo muestra la caja.
7. Contingencia manual con facturas en papel, y el uso del CAFC.
8. Tramitar la autorización del sistema como proveedor y su asociación con cada farmacia.
9. Autenticación y almacenamiento del token y el certificado en la aplicación.

## Fuentes

- [Factura de Compra y Venta](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/archivos-xml-xsd-de-facturas-electronicas/factura-de-compra-y-venta)
- [Factura Compra Venta Bonificaciones](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/archivos-xml-xsd-de-facturas-electronicas/factura-compra-venta-bonificaciones)
- [Nota Crédito-Débito](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/archivos-xml-xsd-de-facturas-electronicas/nota-credito-debito) y [con descuento](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/archivos-xml-xsd-de-facturas-electronicas/nota-credito-debito-descuento)
- [Generación del CUF](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/algoritmos-utilizados/generacion-cuf) y [algoritmo de redondeo](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/algoritmos-utilizados/algoritmo-de-redondeo)
- [Solicitud de CUIS](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/implementacion-servicios-facturacion/codigos/solicitud-cuis) y [de CUFD](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/implementacion-servicios-facturacion/codigos/solicitud-cufd)
- [Sincronización de catálogos](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/implementacion-servicios-facturacion/sincronizacion-codigos-catalogos) y [solicitud de token](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/emision-y-envio-de-facturas/solicitud-token)
- [Emisión y envío](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/emision-y-envio-de-facturas/emision-y-envio), [contingencia y eventos](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/emision-y-envio-de-facturas/contingencia-y-eventos-significativos) y [anulación](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/emision-y-envio-de-facturas/anulacion-de-documentos-fiscales)
- [Sucursales y puntos de venta](https://siatinfo.impuestos.gob.bo/index.php/facturacion-en-linea/requerimientos/sucursales-y-puntos-de-venta)
- [BIT N° 21](https://www.impuestos.gob.bo/wp-content/uploads/2025/10/BIT21.pdf) y [RND 102100000011](https://www.impuestos.gob.bo/wp-content/uploads/2025/10/RND-102100000011.pdf)
- [Versionamiento 2026](https://siatinfo.impuestos.gob.bo/index.php/versionamiento/versionamiento-2026)
