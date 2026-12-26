# Manual de operación

Guía corta para instalar, usar a diario y respaldar **Ventas**. Una PC, una sucursal, sin facturación SIAT por ahora (modo `SIN_FACTURA`).

## Instalar

1. Ejecute `Ventas_0.2.0_x64-setup.exe` (en `src-tauri/target/release/bundle/nsis/` después de `npm run tauri build`). Se instala para el usuario de Windows actual y no pide permisos de administrador.
2. Si Windows no tiene WebView2, el instalador lo descarga.
3. La primera vez se abre el asistente: datos de la farmacia y el usuario administrador.

Los datos quedan en `%APPDATA%\com.jcampos.ventas\ventas.db`. Desinstalar la aplicación no borra esa carpeta.

## Actualizar

Instale la versión nueva encima de la anterior. Al abrirla, la aplicación aplica sola los cambios de la base (migraciones). Antes de actualizar, haga un respaldo (abajo).

## Antes de empezar a vender

En este orden:

1. **Configuración**: nombre de la farmacia, ancho del ticket y carpeta de respaldo (mejor en otro disco o una memoria USB).
2. **Usuarios**: un usuario por persona, con su rol. Nadie comparte su contraseña.
3. **Promociones → Topes de descuento manual**: cuánto puede descontar cada rol sin autorización, y qué roles pueden autorizar. Sin topes, todo descuento manual pide un supervisor.
4. **Ubicaciones**: el Mostrador ya existe. Cree la bodega, la vitrina o una cuarentena si las usa.
5. **Laboratorios** y **Productos**, con su precio y su primer lote. Lo que ya está en el estante se carga en **Existencias → Cargar saldo inicial**.
6. **Compras → Proveedores**.

## El día a día

| Momento | Dónde |
|---|---|
| Abrir la caja con el efectivo inicial | Venta (o Caja) |
| Vender: buscar o escanear, cliente opcional, descuento si corresponde, cobrar, ticket | Venta |
| Ingresos, retiros y gastos de efectivo | Caja |
| Devoluciones y anulaciones; revisar lo devuelto (reingreso o baja) | Devoluciones |
| Recibir mercadería del proveedor | Compras → Nueva compra → Recibir y confirmar |
| Pagar a proveedores; devolverles mercadería | Compras → Por pagar / Devoluciones al proveedor |
| Revisar alertas de vencimiento y stock mínimo | Existencias → Solo con alertas |
| Cerrar la caja contando el efectivo | Caja |

**Descuentos.** Las promociones se aplican solas. Un descuento manual no se suma a una promoción: sin autorización se usa el mayor de los dos; con la autorización de un supervisor (su usuario y contraseña en el mismo momento), el manual reemplaza a la promoción.

**Puntos.** Solo para clientes registrados que aceptaron el programa. Se gana 1 punto por cada Bs 10 pagados en productos de venta libre, cada punto vale Bs 0,10 al canjear, y se puede pagar con puntos hasta la mitad de lo que acumula puntos. Vencen a los 365 días. Si el cliente devuelve una compra, se le devuelven los puntos que canjeó y se le quitan los que ganó.

**Conteo físico.** En Conteo físico, empiece un conteo por ubicación, anote lo que hay en cada lote y ciérrelo. Las diferencias quedan como ajustes y el conteo cerrado es el acta. Evite vender de esa ubicación mientras cuenta.

## Respaldos

- La aplicación copia la base una vez al día a la carpeta configurada (`ventas-AAAA-MM-DD.db`, guarda las últimas 30). Hay un botón **Respaldar ahora** en Configuración.
- Al menos una vez por semana, copie la carpeta de respaldos fuera de la PC.
- Para restaurar: cierre la aplicación, copie el respaldo elegido sobre `%APPDATA%\com.jcampos.ventas\ventas.db` (guarde antes el archivo actual con otro nombre) y vuelva a abrirla.

## Lo que todavía no hace

- Factura SIAT (solo nota de venta sin factura).
- Venta, compra y movimientos de productos con receta o con libro de control (psicotrópicos y estupefacientes).
- Promociones "lleva N, paga M" y combos.
