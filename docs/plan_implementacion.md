# Plan de implementación

Estado: supuestos de las decisiones previas confirmados por el usuario el 2026-12-01 ("están bien tus supuestos"); la implementación aún no empezó. Parte del diseño de datos de `docs/modelo/` (módulos 001 a 006, 512 comprobaciones de esquema). La aplicación sigue siendo la plantilla de Tauri: no hay código de dominio.

## Decisiones previas

Las propuestas 1 a 4 quedan confirmadas. La 5 depende de trámites externos: el ambiente piloto y el token del SIAT todavía no están gestionados, y bloquean solo la Fase 5. Falta además la confirmación del regente o el SEDES sobre los plazos de receta (10 y 15 días).

| # | Decisión | Propuesta | Por qué importa |
|---|---|---|---|
| 1 | ¿Una PC o varias cajas en red? | Una PC con SQLite local | Varias cajas escribiendo a la vez exigen un servidor de base de datos; cambia la arquitectura entera |
| 2 | Roles y permisos | Módulo 007 antes de los casos de uso | Descuentos, FEFO, regente y excepciones de compra dependen de ellos |
| 3 | Impresión | Ticket térmico 80 mm; la factura SIAT en rollo o carta, a definir | Afecta el cierre de venta |
| 4 | Respaldo | Copia automática diaria del archivo SQLite a otra carpeta o unidad | Es el único dato del negocio |
| 5 | Acceso al SIAT | Ambiente piloto y token delegado, tramitados en paralelo | Sin ellos la facturación no se puede probar |

## Arquitectura

```
React (src/)  ──invoke──▶  comandos Tauri (src-tauri/src/comandos/)
                                  │  validan entrada, mapean errores
                                  ▼
                          casos de uso (src-tauri/src/aplicacion/)
                                  │  una transacción BEGIN IMMEDIATE por caso de uso
                                  ▼
                          dominio (reglas puras: FEFO, redondeo, puntos, CUF)
                                  ▼
                          repositorios (rusqlite)  ──▶  SQLite (migraciones = los .sql del modelo)
```

- Los `.sql` de `docs/modelo/` pasan a ser migraciones numeradas. La base de datos sigue siendo la última barrera; Rust no la reemplaza.
- Las vistas `v_venta_descuadre` y `v_compra_descuadre` se consultan dentro de la misma transacción antes de confirmar.
- Dinero en `i64` de centavos y porcentajes en puntos básicos, igual que el esquema. Sin `f64` en cálculos de dinero.
- Cada comando devuelve un error tipado (código estable y mensaje en español); el frontend no interpreta texto de SQLite.
- Dependencias a añadir: `rusqlite` (con `bundled`), `thiserror`, `serde_json`, `time` o `chrono`, y una librería de migraciones simple. El frontend arranca con React Router y un cliente de datos ligero; no hay tests ni linter configurados, así que se añaden `vitest` y `cargo test`.

## Fases

Cada fase termina con algo que se puede usar y probar. Las pruebas de Rust se hacen contra una base en memoria con las migraciones reales.

### Fase 0: base técnica
- Estructura de carpetas, manejo de errores, conexión con `foreign_keys` y `recursive_triggers` activados, migraciones automáticas al arrancar.
- Pruebas que carguen las migraciones y reproduzcan los casos más importantes de `docs/modelo/pruebas/`.
- Respaldo diario y ubicación del archivo de datos.
- Resultado: la app abre, crea la base y se puede respaldar.
- Estado (2026-12-02): hecho en `src-tauri/src/` (errores, conexión, migraciones 001 a 006, respaldo diario, 18 pruebas). Pendiente: reproducir más casos de `pruebas/` en Rust a medida que se construya cada módulo, y elegir otra unidad para los respaldos (Fase 1).

### Fase 1: usuarios, permisos y configuración
- Diseño hecho (2026-12-02): `docs/modelo/007_usuarios_permisos.md` y `.sql`, 90 comprobaciones. Falta confirmar con el dueño y el regente los permisos por rol, los topes de descuento y los parámetros de seguridad (ver su sección "Por confirmar"). Después: copiarlo como migración 007 y programar el inicio de sesión, el chequeo de permisos por comando, la auditoría y el asistente de primer arranque.
- Inicio de sesión local, roles, permisos por acción, auditoría general.
- Configuración de la farmacia y de la sucursal.

### Fase 2: catálogo y stock
- Laboratorios, líneas, productos, presentaciones, códigos de barras y precios.
- Lotes, ubicaciones y movimientos; ajustes, bajas y traslados.
- Pantallas de catálogo y de existencias con alertas de vencimiento y stock mínimo.
- Conteo físico y actas de baja (diseño pendiente).
- Estado (2026-12-02), edición del catálogo: lista y edición de productos (nombre, stock mínimo, días de alerta, con control de cambios simultáneos), activar y desactivar (no con saldo), presentaciones nuevas, códigos de barras y cambio de precio (`aplicacion/productos.rs`, pestaña Productos, 6 pruebas). Probada en la app real (edición, presentaciones, códigos repetidos, precio, desactivar con saldo, vista de solo lectura de la cajera). Faltan laboratorios y líneas.
- Estado (2026-12-02): hecha la parte de existencias: resumen con alertas, lotes, ajustes, bajas, saldo inicial y cambio de estado de lote (`aplicacion/stock.rs`, pestaña Existencias, 10 pruebas). Decisión: la alerta de stock mínimo solo se activa si el producto tiene un mínimo mayor que cero; la regla S de `001` ("menor o igual") marcaría como bajo mínimo todo producto sin mínimo configurado y sin existencias. Pendiente: editar productos y su mínimo, laboratorios y líneas, presentaciones y códigos de barras desde pantalla, traslados entre ubicaciones (hoy hay solo Mostrador), conteo físico, y controlados (esperan los libros de la Fase 4).

### Fase 3: compras
- Estado (2026-12-02): hecho el primer corte para productos no controlados: proveedores, borrador, recepción por lotes con costo repartido exacto, confirmación contra `v_compra_descuadre`, último costo por proveedor y excepciones con motivo (vida útil corta, salto de costo). `aplicacion/compras.rs`, pestaña Compras, 9 pruebas; la pantalla aún no se probó en la app real. Pendiente: pagos y devoluciones al proveedor, autorización de ingreso y asiento de libro para controlados, temperatura de cadena de frío, y el prorrateo de un descuento global (CP13).
- Borrador, recepción por lotes y confirmación (006), con autorización de controlados y cadena de frío.
- Pagos y devoluciones al proveedor.

### Fase 4: venta y caja (el núcleo)
- Estado (2026-12-02, rama `fase-4-devoluciones-anulaciones`): hechas las devoluciones parciales y la anulación completa (`aplicacion/devoluciones.rs`, pestaña Devoluciones, 8 pruebas): vuelven lote por lote a la ubicación `Devoluciones` (sin venta), reembolso exacto por medio de pago que baja el efectivo esperado del turno. Probada en la app real (devolución parcial, anulación, efectivo esperado y ubicación Devoluciones). Revisión de lo devuelto hecha (rama `fase-4-revision-devoluciones`): lista de pendientes, reingreso al Mostrador como traslado (solo lote disponible, vigente, sin cadena de frío ni libro) y baja por daño. Pendiente: autorización de un supervisor para el cajero (`seguridad::autorizar`), plazos de devolución (los define el regente), ventas con puntos o descuento adicional, y revisar lo que espera en Devoluciones (reingreso o baja). Siguen promociones, puntos y controlados.
- Punto de venta: búsqueda por nombre y código, fracciones, FEFO por lote, promociones, puntos y pago mixto.
- Apertura y cierre de turno, retiros, devoluciones y anulaciones.
- Recetas, retirante y asientos de libros para controlados.

### Fase 5: facturación SIAT
- Primero en piloto: CUIS, CUFD, emisión en línea, anulación, eventos significativos y contingencia.
- Cola de envíos con reintentos. Las fórmulas y reglas marcadas como "sin verificar" en `005_facturacion_siat.md` se validan aquí, con el servicio real.

### Fase 6: reportes y cierre
- Kardex valorizado, utilidad, libro de compras, libros y informes de controlados, ventas por turno.
- Instalador, actualización y manual de operación.

## Orden recomendado y primer paso

Fase 0, luego la rebanada más corta que cruza todas las capas: **catálogo mínimo + lote + venta simple con FEFO** (partes de las fases 2 y 4). Con eso se ve una venta real de punta a punta y se comprueba que el diseño aguanta antes de construir el resto. Después se amplía fase por fase.

### Rebanada vertical (2026-12-02)
Hecha en el backend, con 33 pruebas: catálogo mínimo, lote, entrada de stock, apertura de turno y `confirmar_venta` con FEFO por lote, pago mixto, idempotencia y verificación con `v_venta_descuadre`. Solo vende productos de venta libre en modo `SIN_FACTURA`. Después se añadieron los comandos de Tauri, una pantalla mínima de venta y de alta de productos, y datos iniciales provisionales (usuario, mostrador, caja, modo `SIN_FACTURA`). Se comprobó que la app arranca, migra, siembra y respalda; la pantalla se probó solo con un backend simulado (Playwright), no con la base real.

Cierre de día (2026-12-02): resumen del turno por medio de pago, retiros y gastos, cierre con arqueo (el esperado lo calcula la base y una diferencia exige observación) y ticket de 80 mm como texto plano para imprimir desde la ventana. Pendiente: probar con la impresora térmica real, ESC/POS si el controlador del sistema no sirve, nombre de la farmacia desde la configuración, y cierre de turno con permisos.

## Qué falta definir

- **Diseño:** inventario físico y bajas, orden de compra, formatos de reportes.
- **Validación externa:** plazos de recetas con el regente o el SEDES, reglas de controlados, formatos de informes, y las fórmulas del SIAT en el piloto.
- **Operación:** impresoras, lector de códigos de barras, equipo de caja, quién instala y respalda.

## Riesgos

| Riesgo | Mitigación |
|---|---|
| El diseño aún no se probó con código | Empezar por la rebanada vertical antes de más módulos |
| Las reglas del SIAT cambian o difieren del resumen consultado | Aislarlas en un módulo propio y validarlas en el piloto desde la Fase 5; no esperar al final |
| Pérdida de datos por tener un solo archivo | Respaldo automático desde la Fase 0 |
| Dos cajas necesarias más adelante | Decidirlo ahora (decisión 1); migrar después es costoso |
| Reglas de controlados interpretadas mal | Revisión con el regente antes de cerrar la Fase 4 |
