# Plan de implementación

Estado (2026-12-25): fases 0 a 4 implementadas en su primer corte (ver "Hecho"). La facturación SIAT y lo que depende del regente quedan fuera del alcance (ver "Alcance").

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

## Alcance (2026-12-25)

Decisión del usuario: **la facturación SIAT y todo lo que depende del regente quedan fuera del alcance** hasta nuevo aviso. Sale la Fase 5 entera y, de la Fase 4, las recetas, el retirante, los libros de controlados y los plazos de devolución. Los productos con libro de control siguen respondiendo `NO_SOPORTADO` en venta, compra, stock y devoluciones; los de cadena de frío se compran registrando la temperatura (el rango 2,0 a 8,0 °C ya es configurable en `config_compra`). Los diseños 004 y 005 se conservan en `docs/modelo/` y sus tablas siguen en las migraciones.

## Hecho

Cada parte tiene pruebas de Rust contra las migraciones reales y su pantalla.

- **Base técnica (Fase 0):** errores tipados, conexión con `foreign_keys` y `recursive_triggers`, migraciones 001 a 007, respaldo diario verificado.
- **Usuarios, permisos y configuración (Fase 1):** asistente de primer arranque, inicio de sesión, cierre por inactividad, cambio de clave obligado, permisos por comando (`con_sesion`), auditoría, administración de usuarios, configuración de la farmacia y carpeta de respaldo, lista de problemas de instalación (`v_preparacion`), apariencia por PC.
- **Catálogo y stock (Fase 2):** productos (alta con primer lote, edición con `version`, activar y desactivar), presentaciones, códigos de barras y precios; existencias con alertas, lotes, ajustes, bajas, saldo inicial y estado de lote.
- **Compras (Fase 3):** proveedores, borrador, recepción por lotes con costo repartido exacto, confirmación contra `v_compra_descuadre`, excepciones con motivo.
- **Venta y caja (Fase 4):** venta libre `SIN_FACTURA` con FEFO, pago mixto e idempotencia; turno, movimientos de caja y cierre con arqueo; ticket de 80 mm; devoluciones parciales, anulación y revisión de lo devuelto (reingreso o baja).

## Segunda tanda (2026-12-25 y 26)

Los siete pasos acordados están implementados, con pruebas de Rust (145 en total) y pantalla. Ninguno se probó todavía en la app real.

1. **Laboratorios y líneas** (`aplicacion/laboratorios.rs`, pestaña Laboratorios): alta, cambio de nombre y desactivación; el producto elige laboratorio y línea en Productos. Los nombres repetidos se comparan en Rust porque `NOCASE` no iguala tildes en mayúscula.
2. **Ubicaciones y traslados** (`aplicacion/ubicaciones.rs`, pestañas Ubicaciones y Existencias → Trasladar): tipo general, cuarentena o destrucción (de `004`); el tipo solo cambia sin stock. Mostrador y Devoluciones son del sistema. Un traslado son dos `TRASLADO` que suman cero.
3. **Pagos y devoluciones al proveedor** (`aplicacion/cuentas_proveedor.rs`, Compras → Por pagar y Devoluciones al proveedor): el efectivo sale del turno abierto como gasto. En compras: descuento global prorrateado por mayor resto (CP13) y temperatura de cadena de frío; fuera de rango se recibe solo en cuarentena (CF1 y CF2).
4. **Reportes** (`aplicacion/reportes.rs`, pestaña Reportes): ventas por día y por turno, utilidad por tramo de lote, kardex valorizado y libro de compras. Los lotes sin costo se informan aparte.
5. **Descuentos, promociones y puntos** (`dominio/descuentos.rs`, `aplicacion/promociones.rs`, `aplicacion/puntos.rs`, pestañas Promociones y Clientes): promociones de Fase 1, la mejor por lote; descuento manual por línea o al total con tope por rol y autorización de un supervisor verificada en el mismo comando; cotización previa (`cotizar_venta`); clientes, canje con tope, acumulación, vencimientos, deuda y ajustes; devoluciones que restituyen el canje y revierten lo ganado. El ticket muestra los importes brutos y el descuento en su línea.
6. **Conteo físico** (diseño `docs/modelo/008_conteo_fisico.*`, migración 008, `aplicacion/conteos.rs`, pestaña Conteo físico).
7. **Instalador**: NSIS en español, por usuario, versión 0.2.0, ícono propio; `docs/manual_operacion.md`.

Pendientes que no bloquean: probar todo en la app real, probar el ticket con la impresora térmica (ESC/POS solo si el controlador de Windows no sirve), promociones NXM y combos (Fase 2 del 002), exportar reportes.

## Qué falta definir

- **Diseño:** orden de compra.
- **Fuera del alcance por ahora:** plazos de recetas, reglas de controlados y fórmulas del SIAT (necesitan al regente, el SEDES y el piloto del SIAT).
- **Operación:** impresoras, lector de códigos de barras, equipo de caja, quién instala y respalda.

## Riesgos

| Riesgo | Mitigación |
|---|---|
| El diseño aún no se probó con código | Empezar por la rebanada vertical antes de más módulos |
| Las reglas del SIAT cambian o difieren del resumen consultado | Aislarlas en un módulo propio y validarlas en el piloto desde la Fase 5; no esperar al final |
| Pérdida de datos por tener un solo archivo | Respaldo automático desde la Fase 0 |
| Dos cajas necesarias más adelante | Decidirlo ahora (decisión 1); migrar después es costoso |
| Reglas de controlados interpretadas mal | Revisión con el regente antes de cerrar la Fase 4 |
