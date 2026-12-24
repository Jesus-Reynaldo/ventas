-- Borrador de diseño: usuarios, roles, permisos, sesiones, auditoría general y configuración de la farmacia.
-- Se aplica después de 001 a 006, con los mismos PRAGMA (foreign_keys y recursive_triggers = ON).
--
-- Es aditivo: no cambia las tablas anteriores. `usuario.rol` sigue siendo TEXTO (lo usan
-- `tope_descuento_rol` en 002/003 y el chequeo 'REGENTE' de 006); aquí se le añade una tabla `rol` y
-- triggers para que ese texto siempre apunte a un rol existente y activo.
--
-- QUÉ HACE LA BASE Y QUÉ NO: la base no sabe quién tiene la sesión abierta, así que el chequeo
-- "¿puede este usuario hacer esta acción?" lo hace la aplicación (Rust) en cada comando y deja el
-- resultado en `auditoria`. La base garantiza lo que sí puede: que los roles existan, que no se pierda el
-- último administrador, que `solo_regente` se respete, que no se guarde una contraseña en claro y que el
-- historial (auditoría, sesiones) no se edite ni se borre.

---------------------------------------------------------------- Roles y permisos

CREATE TABLE rol (
  codigo      TEXT PRIMARY KEY CHECK (codigo = upper(codigo) AND length(codigo) BETWEEN 3 AND 30 AND codigo NOT GLOB '*[^A-Z_]*'),
  nombre      TEXT NOT NULL CHECK (length(trim(nombre)) > 0),
  es_sistema  INTEGER NOT NULL DEFAULT 0 CHECK (es_sistema IN (0,1)),   -- los de sistema no se borran ni se renombran
  activo      INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1))
) STRICT;

INSERT INTO rol (codigo, nombre, es_sistema) VALUES
  ('ADMINISTRADOR', 'Administrador',         1),
  ('REGENTE',       'Regente farmacéutico',  1),
  ('SUPERVISOR',    'Supervisor',            1),
  ('CAJERO',        'Cajero',                1);

-- Roles que ya usan usuarios existentes (por ejemplo, creados con 003) y no son de los anteriores:
-- se conservan, sin permisos, para no dejar usuarios con un rol inexistente.
INSERT OR IGNORE INTO rol (codigo, nombre)
SELECT DISTINCT rol, rol FROM usuario WHERE rol GLOB '[A-Z][A-Z_][A-Z_]*' AND rol NOT GLOB '*[^A-Z_]*';

-- Catálogo fijo de acciones. Lo amplían las migraciones; la aplicación no lo escribe.
-- solo_regente = 1: solo se puede conceder al rol REGENTE (decisión de 006: la autorización de ingreso
-- de controlados la registra un regente).
CREATE TABLE permiso (
  codigo        TEXT PRIMARY KEY CHECK (codigo NOT GLOB '*[^a-z._]*'),
  descripcion   TEXT NOT NULL,
  solo_regente  INTEGER NOT NULL DEFAULT 0 CHECK (solo_regente IN (0,1))
) STRICT;

INSERT INTO permiso (codigo, descripcion, solo_regente) VALUES
  ('venta.vender',                   'Registrar ventas',                                                  0),
  ('venta.devolver',                 'Registrar devoluciones',                                            0),
  ('venta.anular',                   'Anular una venta',                                                  0),
  ('venta.excepcion_fefo',           'Vender de un lote distinto al de FEFO (S10)',                       0),
  ('caja.turno_propio',              'Abrir, ver y cerrar su propio turno',                               0),
  ('caja.movimiento',                'Registrar ingresos, retiros y gastos de caja',                      0),
  ('caja.turnos_ajenos',             'Ver y cerrar turnos de otros usuarios',                             0),
  ('catalogo.ver',                   'Consultar el catálogo',                                             0),
  ('catalogo.editar',                'Crear y editar productos, presentaciones y laboratorios',           0),
  ('catalogo.precios',               'Cambiar precios',                                                   0),
  ('catalogo.categoria_control',     'Cambiar la categoría de control de un producto (C8)',               1),
  ('stock.ver',                      'Consultar existencias y lotes',                                     0),
  ('stock.ajustar',                  'Ajustes, bajas y traslados de productos no controlados',            0),
  ('stock.controlados',              'Ajustes, bajas y traslados de productos con libro de control',      1),
  ('stock.lote_estado',              'Cambiar el estado de un lote (cuarentena, retiro, anulación)',      0),
  ('stock.reactivar_retirado',       'Pasar un lote RETIRADO a cuarentena',                               1),
  ('compras.registrar',              'Crear y editar compras en borrador',                                0),
  ('compras.confirmar',              'Confirmar una compra y recibir los lotes',                          0),
  ('compras.autorizar_controlados',  'Registrar la autorización de ingreso de controlados (AI1)',         1),
  ('compras.pagos',                  'Registrar pagos a proveedores y devoluciones al proveedor',         0),
  ('receta.registrar',               'Registrar recetas y dispensaciones',                                0),
  ('libros.ver',                     'Consultar los libros de control',                                   1),
  ('libros.informes',                'Emitir los informes de controlados al SEDES',                       1),
  ('fidelidad.ajustar',              'Ajustar puntos de un cliente',                                      0),
  ('reportes.ver',                   'Ver reportes de ventas y existencias',                              0),
  ('reportes.costos',                'Ver costos, márgenes y utilidad',                                   0),
  ('usuarios.gestionar',             'Crear usuarios, asignar roles y desactivarlos',                     0),
  ('usuarios.restablecer_clave',     'Restablecer la contraseña de otro usuario',                         0),
  ('roles.gestionar',                'Crear roles y cambiar sus permisos y topes de descuento',           0),
  ('config.editar',                  'Editar la configuración de la farmacia',                            0),
  ('fiscal.configurar',              'Cambiar el modo de facturación y la configuración fiscal',          0),
  ('respaldo.ver',                   'Ver el estado de los respaldos',                                    0),
  ('respaldo.restaurar',             'Restaurar un respaldo',                                             0),
  ('auditoria.ver',                  'Consultar el registro de auditoría',                                0);

CREATE TABLE rol_permiso (
  rol      TEXT NOT NULL REFERENCES rol(codigo),
  permiso  TEXT NOT NULL REFERENCES permiso(codigo),
  PRIMARY KEY (rol, permiso)
) STRICT, WITHOUT ROWID;

-- Valores iniciales PROPUESTOS (por confirmar con el dueño y el regente). Se pueden cambiar sin migración.
-- El administrador administra el sistema pero no actúa como regente: los permisos solo_regente son del REGENTE.
INSERT INTO rol_permiso (rol, permiso)
SELECT 'ADMINISTRADOR', codigo FROM permiso WHERE solo_regente = 0;

INSERT INTO rol_permiso (rol, permiso)
SELECT 'REGENTE', codigo FROM permiso
WHERE solo_regente = 1 OR codigo IN (
  'venta.vender','venta.devolver','venta.excepcion_fefo','caja.turno_propio','catalogo.ver','catalogo.editar',
  'stock.ver','stock.ajustar','stock.lote_estado','compras.registrar','compras.confirmar','receta.registrar','reportes.ver');

INSERT INTO rol_permiso (rol, permiso) VALUES
  ('SUPERVISOR','venta.vender'),('SUPERVISOR','venta.devolver'),('SUPERVISOR','venta.anular'),
  ('SUPERVISOR','caja.turno_propio'),('SUPERVISOR','caja.movimiento'),('SUPERVISOR','caja.turnos_ajenos'),
  ('SUPERVISOR','catalogo.ver'),('SUPERVISOR','catalogo.precios'),('SUPERVISOR','stock.ver'),('SUPERVISOR','stock.ajustar'),
  ('SUPERVISOR','compras.registrar'),('SUPERVISOR','reportes.ver'),('SUPERVISOR','fidelidad.ajustar'),
  ('CAJERO','venta.vender'),('CAJERO','caja.turno_propio'),('CAJERO','catalogo.ver'),('CAJERO','stock.ver');

CREATE TRIGGER tg_rol_sistema_inmutable BEFORE UPDATE OF codigo, es_sistema ON rol
WHEN NEW.codigo <> OLD.codigo OR (OLD.es_sistema = 1 AND NEW.es_sistema = 0) OR (OLD.es_sistema = 0 AND NEW.es_sistema = 1)
BEGIN SELECT RAISE(ABORT, 'El código de un rol y su condición de rol de sistema no se modifican'); END;

CREATE TRIGGER tg_rol_sin_delete BEFORE DELETE ON rol
BEGIN SELECT RAISE(ABORT, 'Los roles no se eliminan: se desactivan'); END;

CREATE TRIGGER tg_rol_desactivar BEFORE UPDATE OF activo ON rol
WHEN NEW.activo = 0 AND OLD.activo = 1
 AND (OLD.es_sistema = 1 OR EXISTS (SELECT 1 FROM usuario WHERE rol = OLD.codigo AND activo = 1))
BEGIN SELECT RAISE(ABORT, 'No se puede desactivar un rol de sistema o con usuarios activos'); END;

-- Un permiso solo_regente se concede únicamente al rol REGENTE.
CREATE TRIGGER tg_rolperm_solo_regente BEFORE INSERT ON rol_permiso
WHEN NEW.rol <> 'REGENTE' AND (SELECT solo_regente FROM permiso WHERE codigo = NEW.permiso) = 1
BEGIN SELECT RAISE(ABORT, 'Ese permiso solo puede asignarse al rol REGENTE'); END;

-- El administrador no puede quedarse sin poder administrar usuarios, roles y configuración.
CREATE TRIGGER tg_rolperm_admin_minimo BEFORE DELETE ON rol_permiso
WHEN OLD.rol = 'ADMINISTRADOR' AND OLD.permiso IN ('usuarios.gestionar','roles.gestionar','config.editar')
BEGIN SELECT RAISE(ABORT, 'El administrador debe conservar la gestión de usuarios, roles y configuración'); END;

-- Los topes de descuento de 002 son por rol: el rol debe existir.
CREATE TRIGGER tg_tope_rol_existe BEFORE INSERT ON tope_descuento_rol
WHEN NOT EXISTS (SELECT 1 FROM rol WHERE codigo = NEW.rol AND activo = 1)
BEGIN SELECT RAISE(ABORT, 'El rol del tope de descuento no existe o está inactivo'); END;

CREATE VIEW v_permisos_usuario AS
SELECT u.id AS usuario_id, rp.permiso
FROM usuario u
JOIN rol r ON r.codigo = u.rol AND r.activo = 1
JOIN rol_permiso rp ON rp.rol = r.codigo
WHERE u.activo = 1;

---------------------------------------------------------------- Usuarios

ALTER TABLE usuario ADD COLUMN login TEXT CHECK (login IS NULL OR (length(trim(login)) BETWEEN 3 AND 40 AND login NOT GLOB '*[^A-Za-z0-9._-]*'));
-- PHC de Argon2id. La base nunca guarda la contraseña ni la devuelve a la interfaz.
ALTER TABLE usuario ADD COLUMN clave_hash TEXT CHECK (clave_hash IS NULL OR clave_hash LIKE '$argon2id$%');
ALTER TABLE usuario ADD COLUMN debe_cambiar_clave INTEGER NOT NULL DEFAULT 0 CHECK (debe_cambiar_clave IN (0,1));
ALTER TABLE usuario ADD COLUMN intentos_fallidos INTEGER NOT NULL DEFAULT 0 CHECK (intentos_fallidos >= 0);
ALTER TABLE usuario ADD COLUMN bloqueado_hasta TEXT;        -- fecha_hora UTC; NULL si no está bloqueado
ALTER TABLE usuario ADD COLUMN ultimo_acceso TEXT;          -- fecha_hora UTC
ALTER TABLE usuario ADD COLUMN matricula_profesional TEXT;  -- obligatoria para un REGENTE activo

CREATE UNIQUE INDEX ux_usuario_login ON usuario (login COLLATE NOCASE) WHERE login IS NOT NULL;

CREATE TRIGGER tg_usuario_rol_insert BEFORE INSERT ON usuario
WHEN NOT EXISTS (SELECT 1 FROM rol WHERE codigo = NEW.rol AND activo = 1)
BEGIN SELECT RAISE(ABORT, 'El rol no existe o está inactivo'); END;

CREATE TRIGGER tg_usuario_rol_update BEFORE UPDATE OF rol ON usuario
WHEN NEW.rol <> OLD.rol AND NOT EXISTS (SELECT 1 FROM rol WHERE codigo = NEW.rol AND activo = 1)
BEGIN SELECT RAISE(ABORT, 'El rol no existe o está inactivo'); END;

-- Los libros e informes de controlados llevan la matrícula del regente.
CREATE TRIGGER tg_usuario_regente_insert BEFORE INSERT ON usuario
WHEN NEW.rol = 'REGENTE' AND NEW.activo = 1 AND length(trim(coalesce(NEW.matricula_profesional,''))) = 0
BEGIN SELECT RAISE(ABORT, 'Un regente activo necesita su matrícula profesional'); END;

CREATE TRIGGER tg_usuario_regente_update BEFORE UPDATE OF rol, activo, matricula_profesional ON usuario
WHEN NEW.rol = 'REGENTE' AND NEW.activo = 1 AND length(trim(coalesce(NEW.matricula_profesional,''))) = 0
BEGIN SELECT RAISE(ABORT, 'Un regente activo necesita su matrícula profesional'); END;

-- Siempre debe quedar otro administrador activo y con contraseña, o el sistema queda sin gestión.
CREATE TRIGGER tg_usuario_ultimo_admin BEFORE UPDATE OF rol, activo ON usuario
WHEN OLD.rol = 'ADMINISTRADOR' AND OLD.activo = 1 AND (NEW.rol <> 'ADMINISTRADOR' OR NEW.activo = 0)
 AND NOT EXISTS (SELECT 1 FROM usuario o WHERE o.id <> OLD.id AND o.rol = 'ADMINISTRADOR' AND o.activo = 1
                 AND o.clave_hash IS NOT NULL AND o.login IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'Debe quedar al menos otro administrador activo con contraseña'); END;

CREATE TRIGGER tg_usuario_sin_delete BEFORE DELETE ON usuario
BEGIN SELECT RAISE(ABORT, 'Los usuarios no se eliminan: se desactivan'); END;

---------------------------------------------------------------- Sesiones y auditoría

-- Inicio y fin de cada sesión de la aplicación. La sesión viva está en la memoria de la aplicación.
CREATE TABLE sesion (
  id          INTEGER PRIMARY KEY,
  usuario_id  INTEGER NOT NULL REFERENCES usuario(id),
  inicio      TEXT NOT NULL DEFAULT (datetime('now')),
  fin         TEXT,
  motivo_fin  TEXT CHECK (motivo_fin IN ('CIERRE','INACTIVIDAD','CAMBIO_USUARIO','APLICACION_CERRADA')),
  CHECK ((fin IS NULL AND motivo_fin IS NULL) OR (fin IS NOT NULL AND motivo_fin IS NOT NULL AND fin >= inicio))
) STRICT;

CREATE INDEX ix_sesion_usuario ON sesion (usuario_id, inicio);

CREATE TRIGGER tg_sesion_cierre BEFORE UPDATE ON sesion
WHEN OLD.fin IS NOT NULL OR NEW.usuario_id <> OLD.usuario_id OR NEW.inicio <> OLD.inicio
BEGIN SELECT RAISE(ABORT, 'Una sesión solo se cierra una vez y no cambia sus datos'); END;

CREATE TRIGGER tg_sesion_sin_delete BEFORE DELETE ON sesion
BEGIN SELECT RAISE(ABORT, 'Las sesiones no se eliminan'); END;

-- Registro general de acciones relevantes: inicios de sesión (también los fallidos), cambios de
-- configuración, roles y permisos, usuarios, precios, ajustes de stock, autorizaciones y acciones
-- denegadas. Solo se agregan filas.
CREATE TABLE auditoria (
  id              INTEGER PRIMARY KEY,
  fecha_hora      TEXT NOT NULL DEFAULT (datetime('now')),
  usuario_id      INTEGER REFERENCES usuario(id),          -- NULL: aún sin identificar (login fallido)
  accion          TEXT NOT NULL CHECK (length(trim(accion)) > 0),   -- 'LOGIN', 'LOGIN_FALLIDO', 'ROL_PERMISO_CAMBIADO'...
  resultado       TEXT NOT NULL DEFAULT 'OK' CHECK (resultado IN ('OK','DENEGADO')),
  permiso         TEXT REFERENCES permiso(codigo),          -- el que se exigía, sobre todo si fue DENEGADO
  entidad         TEXT,
  entidad_id      INTEGER,
  autorizado_por  INTEGER REFERENCES usuario(id),
  detalle         TEXT CHECK (detalle IS NULL OR json_valid(detalle)),   -- valores anterior y nuevo; nunca contraseñas
  CHECK (autorizado_por IS NULL OR autorizado_por <> usuario_id),
  CHECK (entidad_id IS NULL OR entidad IS NOT NULL)
) STRICT;

CREATE INDEX ix_auditoria_fecha ON auditoria (fecha_hora);
CREATE INDEX ix_auditoria_entidad ON auditoria (entidad, entidad_id);
CREATE INDEX ix_auditoria_usuario ON auditoria (usuario_id, fecha_hora);

CREATE TRIGGER tg_auditoria_sin_update BEFORE UPDATE ON auditoria
BEGIN SELECT RAISE(ABORT, 'La auditoría no se edita'); END;
CREATE TRIGGER tg_auditoria_sin_delete BEFORE DELETE ON auditoria
BEGIN SELECT RAISE(ABORT, 'La auditoría no se elimina'); END;

---------------------------------------------------------------- Configuración de la farmacia

-- Una sola fila (una sucursal). Los datos fiscales (NIT, razón social para facturar) viven en
-- `config_fiscal` (005), que es versionada; aquí no se duplican.
CREATE TABLE config_farmacia (
  id                      INTEGER PRIMARY KEY CHECK (id = 1),
  configurada             INTEGER NOT NULL DEFAULT 0 CHECK (configurada IN (0,1)),
  nombre_comercial        TEXT NOT NULL CHECK (length(trim(nombre_comercial)) > 0),
  direccion               TEXT,
  ciudad                  TEXT,
  telefono                TEXT,
  leyenda_ticket          TEXT,
  ancho_ticket_mm         INTEGER NOT NULL DEFAULT 80 CHECK (ancho_ticket_mm IN (58,80)),
  -- Respaldos: carpeta o unidad distinta a la de los datos. NULL = subcarpeta de la aplicación.
  ruta_respaldos          TEXT,
  respaldos_conservar     INTEGER NOT NULL DEFAULT 30 CHECK (respaldos_conservar >= 7),
  -- Seguridad de acceso (valores propuestos).
  minutos_inactividad     INTEGER NOT NULL DEFAULT 10 CHECK (minutos_inactividad BETWEEN 1 AND 480),
  max_intentos_clave      INTEGER NOT NULL DEFAULT 5  CHECK (max_intentos_clave BETWEEN 3 AND 20),
  minutos_bloqueo_clave   INTEGER NOT NULL DEFAULT 5  CHECK (minutos_bloqueo_clave BETWEEN 1 AND 1440),
  largo_minimo_clave      INTEGER NOT NULL DEFAULT 6  CHECK (largo_minimo_clave BETWEEN 4 AND 64)
) STRICT;

INSERT INTO config_farmacia (id, nombre_comercial) VALUES (1, 'FARMACIA');

CREATE TRIGGER tg_configfarmacia_sin_delete BEFORE DELETE ON config_farmacia
BEGIN SELECT RAISE(ABORT, 'La configuración de la farmacia no se elimina'); END;

-- Lista de preparación de la instalación. Debe estar vacía de ERROR antes de operar; los AVISO no bloquean.
CREATE VIEW v_preparacion AS
SELECT 'SIN_ADMINISTRADOR_CON_CLAVE' AS problema, 'ERROR' AS nivel
WHERE NOT EXISTS (SELECT 1 FROM usuario WHERE rol = 'ADMINISTRADOR' AND activo = 1 AND clave_hash IS NOT NULL AND login IS NOT NULL)
UNION ALL SELECT 'FARMACIA_SIN_CONFIGURAR', 'ERROR' WHERE (SELECT configurada FROM config_farmacia WHERE id = 1) = 0
UNION ALL SELECT 'SIN_PUNTO_DE_VENTA', 'ERROR' WHERE NOT EXISTS (SELECT 1 FROM punto_venta WHERE activo = 1)
UNION ALL SELECT 'SIN_UBICACION_DE_VENTA', 'ERROR' WHERE NOT EXISTS (SELECT 1 FROM ubicacion WHERE activo = 1 AND permite_venta = 1)
UNION ALL SELECT 'SIN_CONFIGURACION_FISCAL', 'ERROR' WHERE NOT EXISTS (SELECT 1 FROM config_fiscal)
UNION ALL SELECT 'SIN_REGENTE_ACTIVO', 'AVISO' WHERE NOT EXISTS (SELECT 1 FROM usuario WHERE rol = 'REGENTE' AND activo = 1 AND clave_hash IS NOT NULL)
UNION ALL SELECT 'SIN_TOPES_DE_DESCUENTO', 'AVISO' WHERE NOT EXISTS (SELECT 1 FROM tope_descuento_rol WHERE max_manual_pb > 0 AND puede_autorizar = 1);
