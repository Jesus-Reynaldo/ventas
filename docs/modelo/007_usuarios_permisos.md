# Usuarios, roles, permisos, auditoría y configuración de la farmacia

Estado: borrador de diseño. Esquema: [007_usuarios_permisos.sql](007_usuarios_permisos.sql), que se aplica después del 001 al 006. Todavía no está integrado en la aplicación. Los valores marcados "propuesto" no están confirmados por el usuario.

## Alcance

Cierra la Fase 1 del plan: inicio de sesión local, roles, permisos por acción, auditoría general y configuración de la farmacia y de la sucursal. Es **aditivo**: no modifica tablas anteriores. `usuario.rol` sigue siendo texto porque lo usan `tope_descuento_rol` (002) y el control `REGENTE` de 006; el 007 añade la tabla `rol` y triggers para que ese texto siempre apunte a un rol existente y activo.

**Quién controla qué.** La base no sabe quién tiene la sesión abierta, así que "¿puede este usuario hacer esto?" lo comprueba la aplicación en cada comando. La base garantiza lo que sí puede: roles existentes, el último administrador, `solo_regente`, contraseñas que no están en claro y historiales que no se editan.

## Tablas

```
rol ─< rol_permiso >─ permiso
rol ─< usuario ─< sesion
usuario ─< auditoria >─ permiso
config_farmacia (una fila)
v_permisos_usuario · v_preparacion
```

| Tabla | Contenido |
|---|---|
| `rol` | Cuatro de sistema (ADMINISTRADOR, REGENTE, SUPERVISOR, CAJERO) y los que cree la farmacia |
| `permiso` | Catálogo fijo de 34 acciones; lo amplían las migraciones |
| `rol_permiso` | Qué puede hacer cada rol; editable sin migración |
| `usuario` (columnas nuevas) | `login`, `clave_hash`, `debe_cambiar_clave`, `intentos_fallidos`, `bloqueado_hasta`, `ultimo_acceso`, `matricula_profesional` |
| `sesion` | Inicio y fin de cada sesión (la sesión viva está en la memoria de la aplicación) |
| `auditoria` | Registro general de acciones, también las denegadas y los inicios fallidos |
| `config_farmacia` | Nombre, dirección, ticket, carpeta de respaldos y parámetros de seguridad |

Los datos fiscales (NIT, razón social para facturar) siguen en `config_fiscal` (005), que es versionada. No se duplican.

## Reglas

Control: **BD** (el esquema, probado), **App** (casos de uso en Rust, pendientes).

### Usuarios y roles

| ID | Regla | Control |
|---|---|---|
| U1 | El rol de un usuario existe y está activo | BD |
| U2 | Los usuarios y los roles no se eliminan; se desactivan | BD |
| U3 | Siempre queda otro administrador activo con login y contraseña; no se puede desactivar ni cambiar de rol al único | BD |
| U4 | Un regente activo tiene matrícula profesional (la usan los libros y los informes) | BD |
| U5 | El login es único sin distinguir mayúsculas, de 3 a 40 caracteres (letras, números, `.`, `_`, `-`) | BD |
| U6 | La contraseña se guarda como PHC de Argon2id; la base rechaza cualquier otro formato | BD (formato) / App (hash) |
| U7 | Largo mínimo de contraseña según `config_farmacia.largo_minimo_clave` (propuesto 6) | App |
| U8 | Un usuario nuevo o con la contraseña restablecida debe cambiarla al entrar (`debe_cambiar_clave`) | App |
| U9 | Cada rol de sistema conserva su código; no se desactiva; un rol con usuarios activos no se desactiva | BD |
| U10 | Un rol propio se crea con un código en mayúsculas (`AUXILIAR`) y recibe permisos comunes | BD |

### Permisos

| ID | Regla | Control |
|---|---|---|
| P1 | Cada comando exige un permiso de `v_permisos_usuario`; sin él responde `SIN_PERMISO` y registra una fila `DENEGADO` | App |
| P2 | Los permisos `solo_regente` solo se conceden al rol REGENTE | BD |
| P3 | El administrador conserva `usuarios.gestionar`, `roles.gestionar` y `config.editar` | BD |
| P4 | El administrador no recibe los permisos `solo_regente`: administrar el sistema no es actuar como regente | BD (datos iniciales) |
| P5 | Un usuario no se autoriza a sí mismo: quien autoriza es otro usuario con el permiso o el tope necesario | BD (003 y `auditoria`) / App |
| P6 | Autorizar es identificarse: el supervisor escribe su contraseña, la aplicación la verifica y registra `autorizado_por` en la acción y en `auditoria` | App |
| P7 | Los topes de descuento (002) siguen por rol y no se duplican como permiso; el rol del tope debe existir | BD |

### Sesión y acceso

| ID | Regla | Control |
|---|---|---|
| S1 | Tras `max_intentos_clave` fallos (propuesto 5) el usuario se bloquea `minutos_bloqueo_clave` (propuesto 5). El fallo se guarda aun sin identificar al usuario | App |
| S2 | La sesión se bloquea tras `minutos_inactividad` (propuesto 10); volver a entrar pide la contraseña | App |
| S3 | Cada sesión se registra una vez al abrir y se cierra una vez, con un motivo | BD |
| S4 | Cambiar de usuario en el turno no cierra el turno: el turno es del usuario que lo abrió y solo él lo cierra. Un supervisor con `caja.turnos_ajenos` puede cerrar el de otro | App |

### Auditoría

| ID | Regla | Control |
|---|---|---|
| A1 | `auditoria` solo recibe filas; no se edita ni se borra | BD |
| A2 | Se registran: inicios de sesión y fallidos, cambios de roles y permisos, de usuarios y de configuración, de precios y de categoría de control, ajustes y bajas de stock, autorizaciones y acciones denegadas | App |
| A3 | `detalle` es JSON con el valor anterior y el nuevo. Nunca guarda contraseñas, hashes ni tokens | BD (JSON válido) / App |
| A4 | Quien autoriza es distinto de quien actúa | BD |

## Permisos iniciales por rol (propuesto)

| Área | Cajero | Supervisor | Regente | Administrador |
|---|---|---|---|---|
| Vender; turno propio | sí | sí | sí | sí |
| Devolver, anular, movimientos de caja, turnos ajenos | no | sí | devolver | sí |
| Excepción FEFO | no | no | sí | sí |
| Catálogo: ver / editar / precios | ver | ver, precios | ver, editar | todo |
| Categoría de control (C8) | no | no | sí | no |
| Stock: ajustar, estado de lote | ver | ajustar | ajustar, estado | todo |
| Stock de controlados; reactivar retirado | no | no | sí | no |
| Compras: registrar, confirmar, pagos | no | registrar | registrar, confirmar | todo |
| Autorización de ingreso de controlados (AI1) | no | no | sí | no |
| Recetas | no | no | sí | sí |
| Libros e informes de controlados | no | no | sí | no |
| Puntos de clientes | no | ajustar | no | sí |
| Reportes; costos y utilidad | no | reportes | reportes | todo |
| Usuarios, roles, configuración, fiscal, respaldos, auditoría | no | no | no | sí |

Que el administrador no vea los libros de controlados y que el supervisor no pueda confirmar compras son decisiones de diseño por confirmar con el dueño y el regente. Cambiarlas es editar `rol_permiso`, sin migración.

## Flujos

**Primer arranque.** La instalación crea el usuario provisional "Administrador" sin contraseña. La aplicación consulta `v_preparacion`: mientras haya filas `ERROR` solo muestra el asistente de configuración (contraseña del administrador, datos de la farmacia, punto de venta, ubicación de venta y modo de facturación). Un `AVISO` no bloquea, pero se muestra: "sin regente activo" impide vender controlados desde la Fase 4, y "sin topes de descuento" significa que nadie puede autorizar descuentos manuales.

**Inicio de sesión.** Login y contraseña. La aplicación verifica el hash con Argon2id, comprueba el bloqueo, reinicia los intentos, guarda `ultimo_acceso`, abre una fila en `sesion` y, si `debe_cambiar_clave`, exige cambiarla antes de seguir.

**Autorización.** Para un descuento sobre el tope, una excepción FEFO o un retiro de caja que lo exija, el supervisor escribe su contraseña en el mismo puesto. La aplicación comprueba el permiso o el tope, que sea otro usuario, y guarda su id en `autorizado_por` de la acción y en `auditoria`.

**Contraseña olvidada.** Quien tenga `usuarios.restablecer_clave` fija una temporal y marca `debe_cambiar_clave`. Si se pierde la del único administrador, el restablecimiento es manual con la base: queda como procedimiento a documentar en el manual de operación.

## Qué se verificó

`pruebas/probar_007.py` carga 001 a 007 y comprueba 90 casos: roles y permisos iniciales, rol existente al crear y cambiar un usuario, matrícula del regente, login único, formato del hash, el último administrador, gestión de roles y de permisos, `solo_regente`, topes por rol, permisos efectivos, sesiones, auditoría, configuración de una fila, la lista de preparación y la migración sobre una base con usuarios que ya tenían otro rol.

```
python pruebas/probar_007.py 001_catalogo_lotes.sql 002_promociones_fidelidad.sql 003_ventas_caja.sql 004_recetas_libros.sql 005_facturacion_siat.sql 006_compras_proveedores.sql 007_usuarios_permisos.sql
```

No se probó con la aplicación: la verificación de contraseñas, el bloqueo, el temporizador de inactividad y el chequeo de permisos por comando son de Rust.

## Por confirmar

| Tema | Quién |
|---|---|
| Permisos por rol de la tabla anterior | Dueño y regente |
| Topes de descuento de cada rol (sin filas iniciales: nadie autoriza descuentos hasta definirlos) | Dueño |
| Largo mínimo de contraseña (6), intentos (5), bloqueo (5 min), inactividad (10 min) | Dueño |
| Si el cajero puede hacer retiros y gastos pequeños sin autorización, y hasta qué monto | Dueño |
| Si se necesita PIN rápido para autorizar en vez de la contraseña completa | Dueño |
| Quién puede cerrar el turno de otro y con qué observación | Dueño |

## Fuera de este bloque

- **Varias sucursales o cajas en red:** no se modela; `config_farmacia` es una sola fila.
- **Segundo factor y recuperación por correo:** no se considera para una sola PC local.
- **Cifrado de la base de datos y de los respaldos:** pendiente de decidir; protege contra el robo del equipo o del disco de respaldo.
