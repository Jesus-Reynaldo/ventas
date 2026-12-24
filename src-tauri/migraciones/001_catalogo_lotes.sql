-- Borrador de diseño: catálogo, presentaciones, lotes y stock (SQLite >= 3.37).
-- Cada conexión debe activar:
--   PRAGMA foreign_keys = ON;
--   PRAGMA recursive_triggers = ON;  -- para que REPLACE no salte los triggers de borrado
-- Cantidades: enteros en la unidad base. Dinero: enteros en centavos de Bs.
-- fecha_hora: UTC 'YYYY-MM-DD HH:MM:SS'. Vencimientos y vigencias: fecha local 'YYYY-MM-DD'.

-- Mínimo para las referencias; se detalla en el módulo de usuarios.
CREATE TABLE usuario (
  id      INTEGER PRIMARY KEY,
  nombre  TEXT NOT NULL,
  activo  INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1))
) STRICT;

---------------------------------------------------------------- Catálogo

CREATE TABLE laboratorio (
  id      INTEGER PRIMARY KEY,
  nombre  TEXT NOT NULL UNIQUE COLLATE NOCASE,
  activo  INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1))
) STRICT;

-- Agrupación comercial opcional dentro de un laboratorio (por ejemplo, línea pediátrica), para reportes y metas.
CREATE TABLE linea (
  id              INTEGER PRIMARY KEY,
  laboratorio_id  INTEGER NOT NULL REFERENCES laboratorio(id),
  nombre          TEXT NOT NULL COLLATE NOCASE,
  activo          INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1)),
  UNIQUE (laboratorio_id, nombre)
) STRICT;

CREATE TABLE forma_farmaceutica (
  id      INTEGER PRIMARY KEY,
  nombre  TEXT NOT NULL UNIQUE COLLATE NOCASE
) STRICT;

CREATE TABLE categoria_control (
  id               INTEGER PRIMARY KEY,
  codigo           TEXT NOT NULL UNIQUE,
  nombre           TEXT NOT NULL,
  tipo_receta      TEXT NOT NULL CHECK (tipo_receta IN ('NINGUNA','SIMPLE','ARCHIVADA','VALORADA')),
  retiene_receta   INTEGER NOT NULL CHECK (retiene_receta IN (0,1)),
  requiere_libro   INTEGER NOT NULL CHECK (requiere_libro IN (0,1))
) STRICT;

-- Valores iniciales; debe validarlos un regente farmacéutico.
INSERT INTO categoria_control (codigo, nombre, tipo_receta, retiene_receta, requiere_libro) VALUES
  ('LIBRE',          'Venta libre',    'NINGUNA',   0, 0),
  ('RECETA',         'Bajo receta',    'SIMPLE',    0, 0),
  ('PSICOTROPICO',   'Psicotrópico',   'ARCHIVADA', 1, 1),
  ('ESTUPEFACIENTE', 'Estupefaciente', 'VALORADA',  1, 1);

CREATE TABLE producto (
  id                     INTEGER PRIMARY KEY,
  codigo_interno         TEXT NOT NULL UNIQUE COLLATE NOCASE,
  tipo                   TEXT NOT NULL CHECK (tipo IN ('MEDICAMENTO','INSUMO','OTRO')),
  nombre_comercial       TEXT NOT NULL,
  laboratorio_id         INTEGER REFERENCES laboratorio(id),
  linea_id               INTEGER REFERENCES linea(id),   -- opcional; debe ser del mismo laboratorio
  forma_farmaceutica_id  INTEGER REFERENCES forma_farmaceutica(id),
  categoria_control_id   INTEGER NOT NULL REFERENCES categoria_control(id),
  es_antimicrobiano      INTEGER NOT NULL DEFAULT 0 CHECK (es_antimicrobiano IN (0,1)),
  registro_sanitario     TEXT,
  unidad_base            TEXT NOT NULL,   -- tableta, ampolla, frasco, unidad...
  maneja_lote            INTEGER NOT NULL DEFAULT 1 CHECK (maneja_lote IN (0,1)),
  maneja_vencimiento     INTEGER NOT NULL DEFAULT 1 CHECK (maneja_vencimiento IN (0,1)),
  stock_minimo           INTEGER NOT NULL DEFAULT 0 CHECK (stock_minimo >= 0),
  dias_alerta_venc       INTEGER NOT NULL DEFAULT 90 CHECK (dias_alerta_venc >= 0),
  activo                 INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1)),
  version                INTEGER NOT NULL DEFAULT 1,  -- bloqueo optimista
  CHECK (tipo <> 'MEDICAMENTO' OR (maneja_lote = 1 AND maneja_vencimiento = 1))
) STRICT;

CREATE INDEX ix_producto_nombre ON producto (nombre_comercial COLLATE NOCASE);
CREATE INDEX ix_producto_linea ON producto (linea_id);

-- La línea debe pertenecer al laboratorio del producto.
CREATE TRIGGER tg_producto_linea_insert BEFORE INSERT ON producto
WHEN NEW.linea_id IS NOT NULL
 AND (SELECT laboratorio_id FROM linea WHERE id = NEW.linea_id) IS NOT NEW.laboratorio_id
BEGIN SELECT RAISE(ABORT, 'La línea no pertenece al laboratorio del producto'); END;

CREATE TRIGGER tg_producto_linea_update BEFORE UPDATE OF linea_id, laboratorio_id ON producto
WHEN NEW.linea_id IS NOT NULL
 AND (SELECT laboratorio_id FROM linea WHERE id = NEW.linea_id) IS NOT NEW.laboratorio_id
BEGIN SELECT RAISE(ABORT, 'La línea no pertenece al laboratorio del producto'); END;

CREATE TRIGGER tg_linea_laboratorio_fijo BEFORE UPDATE OF laboratorio_id ON linea
WHEN NEW.laboratorio_id <> OLD.laboratorio_id AND EXISTS (SELECT 1 FROM producto WHERE linea_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'La línea tiene productos: no se puede cambiar de laboratorio'); END;

CREATE TABLE principio_activo (
  id      INTEGER PRIMARY KEY,
  nombre  TEXT NOT NULL UNIQUE COLLATE NOCASE
) STRICT;

CREATE TABLE producto_principio_activo (
  producto_id          INTEGER NOT NULL REFERENCES producto(id),
  principio_activo_id  INTEGER NOT NULL REFERENCES principio_activo(id),
  concentracion        TEXT NOT NULL,   -- '500 mg', '250 mg/5 mL'
  PRIMARY KEY (producto_id, principio_activo_id)
) STRICT;

CREATE INDEX ix_ppa_principio ON producto_principio_activo (principio_activo_id);

---------------------------------------------------------------- Proveedores

-- Proveedor = quien vende (droguería, distribuidor). Laboratorio = quien fabrica. No son lo mismo:
-- un distribuidor trae productos de muchos laboratorios. Si el fabricante vende directo, el proveedor
-- apunta a su laboratorio (laboratorio_id) y no se duplica el dato.
CREATE TABLE proveedor (
  id              INTEGER PRIMARY KEY,
  nombre          TEXT NOT NULL UNIQUE COLLATE NOCASE,
  nit             TEXT,
  laboratorio_id  INTEGER REFERENCES laboratorio(id),
  telefono        TEXT,
  email           TEXT,
  activo          INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1)),
  CHECK (nit IS NULL OR length(trim(nit)) > 0)
) STRICT;

CREATE UNIQUE INDEX ux_proveedor_nit ON proveedor (nit) WHERE nit IS NOT NULL;
CREATE UNIQUE INDEX ux_proveedor_laboratorio ON proveedor (laboratorio_id) WHERE laboratorio_id IS NOT NULL;

-- Qué productos ofrece cada proveedor. El costo es una referencia; el costo real queda en cada compra.
CREATE TABLE producto_proveedor (
  producto_id            INTEGER NOT NULL REFERENCES producto(id),
  proveedor_id           INTEGER NOT NULL REFERENCES proveedor(id),
  codigo_proveedor       TEXT,
  presentacion_id        INTEGER REFERENCES presentacion(id),   -- presentación en la que se compra
  ultimo_costo_centavos  INTEGER CHECK (ultimo_costo_centavos > 0),
  ultimo_costo_fecha     TEXT,
  activo                 INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1)),
  PRIMARY KEY (producto_id, proveedor_id),
  CHECK (ultimo_costo_centavos IS NULL OR (presentacion_id IS NOT NULL AND ultimo_costo_fecha IS NOT NULL)),
  CHECK (codigo_proveedor IS NULL OR length(trim(codigo_proveedor)) > 0)
) STRICT;

CREATE UNIQUE INDEX ux_producto_proveedor_codigo ON producto_proveedor (proveedor_id, codigo_proveedor)
  WHERE codigo_proveedor IS NOT NULL;

---------------------------------------------------------------- Presentaciones

CREATE TABLE presentacion (
  id           INTEGER PRIMARY KEY,
  producto_id  INTEGER NOT NULL REFERENCES producto(id),
  nombre       TEXT NOT NULL,           -- 'Tableta', 'Blíster x10', 'Caja x100'
  factor       INTEGER NOT NULL CHECK (factor >= 1),
  se_vende     INTEGER NOT NULL DEFAULT 1 CHECK (se_vende IN (0,1)),
  se_compra    INTEGER NOT NULL DEFAULT 0 CHECK (se_compra IN (0,1)),
  activo       INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1)),
  UNIQUE (producto_id, nombre)
) STRICT;

-- Como máximo una presentación base activa por producto (la existencia la valida la aplicación).
CREATE UNIQUE INDEX ux_presentacion_base ON presentacion (producto_id) WHERE factor = 1 AND activo = 1;

CREATE TRIGGER tg_presentacion_inmutable
BEFORE UPDATE OF factor, producto_id ON presentacion
WHEN NEW.factor <> OLD.factor OR NEW.producto_id <> OLD.producto_id
BEGIN
  SELECT RAISE(ABORT, 'El factor y el producto no se modifican: cree otra presentación');
END;

CREATE TRIGGER tg_prodprov_presentacion BEFORE INSERT ON producto_proveedor
WHEN NEW.presentacion_id IS NOT NULL
 AND NOT EXISTS (SELECT 1 FROM presentacion WHERE id = NEW.presentacion_id AND producto_id = NEW.producto_id)
BEGIN SELECT RAISE(ABORT, 'La presentación no pertenece al producto'); END;

CREATE TABLE codigo_barras (
  codigo           TEXT PRIMARY KEY,
  presentacion_id  INTEGER NOT NULL REFERENCES presentacion(id)
) STRICT;

-- Historial de precios: se agrega una fila nueva en cada cambio.
CREATE TABLE precio_presentacion (
  id                INTEGER PRIMARY KEY,
  presentacion_id   INTEGER NOT NULL REFERENCES presentacion(id),
  precio_centavos   INTEGER NOT NULL CHECK (precio_centavos > 0),
  vigente_desde     TEXT NOT NULL,      -- fecha_hora UTC
  usuario_id        INTEGER NOT NULL REFERENCES usuario(id),
  UNIQUE (presentacion_id, vigente_desde)
) STRICT;

---------------------------------------------------------------- Lotes y stock

CREATE TABLE ubicacion (
  id           INTEGER PRIMARY KEY,
  nombre       TEXT NOT NULL UNIQUE COLLATE NOCASE,
  permite_venta INTEGER NOT NULL DEFAULT 1 CHECK (permite_venta IN (0,1)),
  activo       INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1))
) STRICT;

CREATE TABLE lote (
  id                 INTEGER PRIMARY KEY,
  producto_id        INTEGER NOT NULL REFERENCES producto(id),
  numero             TEXT NOT NULL COLLATE NOCASE,  -- 'S/L' si el producto no maneja lote
  fecha_vencimiento  TEXT CHECK (fecha_vencimiento IS NULL OR fecha_vencimiento IS date(fecha_vencimiento)),
  estado             TEXT NOT NULL DEFAULT 'DISPONIBLE'
                     CHECK (estado IN ('DISPONIBLE','CUARENTENA','RETIRADO','ANULADO')),
  creado_en          TEXT NOT NULL DEFAULT (datetime('now'))
) STRICT;

-- ANULADO = lote registrado por error. Libera el número para registrarlo correctamente.
CREATE UNIQUE INDEX ux_lote_numero ON lote (producto_id, numero) WHERE estado <> 'ANULADO';

CREATE TRIGGER tg_lote_anular_sin_stock
BEFORE UPDATE OF estado ON lote
WHEN NEW.estado = 'ANULADO'
 AND EXISTS (SELECT 1 FROM existencia WHERE lote_id = OLD.id AND cantidad > 0)
BEGIN
  SELECT RAISE(ABORT, 'Antes de anular el lote, deje su saldo en cero');
END;

CREATE TRIGGER tg_lote_anulado_final
BEFORE UPDATE OF estado ON lote
WHEN OLD.estado = 'ANULADO' AND NEW.estado <> 'ANULADO'
BEGIN
  SELECT RAISE(ABORT, 'Un lote anulado no se reactiva');
END;

CREATE INDEX ix_lote_fefo ON lote (producto_id, estado, fecha_vencimiento);

CREATE TRIGGER tg_lote_vencimiento_obligatorio
BEFORE INSERT ON lote
WHEN NEW.fecha_vencimiento IS NULL
 AND (SELECT maneja_vencimiento FROM producto WHERE id = NEW.producto_id) = 1
BEGIN
  SELECT RAISE(ABORT, 'Este producto exige fecha de vencimiento');
END;

CREATE TRIGGER tg_lote_inmutable
BEFORE UPDATE OF producto_id, numero, fecha_vencimiento ON lote
WHEN EXISTS (SELECT 1 FROM movimiento_stock WHERE lote_id = OLD.id)
BEGIN
  SELECT RAISE(ABORT, 'El lote ya tiene movimientos: no se puede modificar su identidad');
END;

CREATE TRIGGER tg_producto_unidad_inmutable
BEFORE UPDATE OF unidad_base ON producto
WHEN NEW.unidad_base <> OLD.unidad_base
 AND EXISTS (SELECT 1 FROM lote WHERE producto_id = OLD.id)
BEGIN
  SELECT RAISE(ABORT, 'La unidad base no se modifica si el producto tiene lotes');
END;

CREATE TABLE lote_estado_historial (
  id               INTEGER PRIMARY KEY,
  lote_id          INTEGER NOT NULL REFERENCES lote(id),
  estado_anterior  TEXT NOT NULL,
  estado_nuevo     TEXT NOT NULL,
  motivo           TEXT NOT NULL CHECK (length(trim(motivo)) > 0),
  usuario_id       INTEGER NOT NULL REFERENCES usuario(id),
  fecha_hora       TEXT NOT NULL DEFAULT (datetime('now'))
) STRICT;

CREATE TABLE existencia (
  lote_id       INTEGER NOT NULL REFERENCES lote(id),
  ubicacion_id  INTEGER NOT NULL REFERENCES ubicacion(id),
  cantidad      INTEGER NOT NULL CHECK (cantidad >= 0),
  PRIMARY KEY (lote_id, ubicacion_id)
) STRICT;

CREATE TABLE movimiento_stock (
  id                    INTEGER PRIMARY KEY,
  lote_id               INTEGER NOT NULL REFERENCES lote(id),
  ubicacion_id          INTEGER NOT NULL REFERENCES ubicacion(id),
  tipo                  TEXT NOT NULL CHECK (tipo IN (
                          'SALDO_INICIAL','COMPRA','VENTA','DEVOLUCION_CLIENTE','DEVOLUCION_PROVEEDOR',
                          'AJUSTE','BAJA_VENCIMIENTO','BAJA_DANO','TRASLADO')),
  cantidad              INTEGER NOT NULL CHECK (cantidad <> 0),
  costo_total_centavos  INTEGER CHECK (costo_total_centavos >= 0),  -- en entradas con costo
  motivo                TEXT,
  referencia_tipo       TEXT,
  referencia_id         INTEGER,
  clave_operacion       TEXT NOT NULL UNIQUE,  -- evita registrar dos veces un reintento
  usuario_id            INTEGER NOT NULL REFERENCES usuario(id),
  fecha_hora            TEXT NOT NULL DEFAULT (datetime('now')),
  CHECK (tipo NOT IN ('SALDO_INICIAL','COMPRA','DEVOLUCION_CLIENTE') OR cantidad > 0),
  CHECK (tipo NOT IN ('VENTA','DEVOLUCION_PROVEEDOR','BAJA_VENCIMIENTO','BAJA_DANO') OR cantidad < 0),
  CHECK (tipo NOT IN ('AJUSTE','BAJA_DANO') OR length(trim(coalesce(motivo,''))) > 0)
) STRICT;

CREATE INDEX ix_mov_lote ON movimiento_stock (lote_id, fecha_hora);
CREATE INDEX ix_mov_referencia ON movimiento_stock (referencia_tipo, referencia_id);

CREATE TRIGGER tg_mov_lote_anulado
BEFORE INSERT ON movimiento_stock
WHEN (SELECT estado FROM lote WHERE id = NEW.lote_id) = 'ANULADO'
BEGIN
  SELECT RAISE(ABORT, 'Un lote anulado no admite movimientos');
END;

-- Última barrera: no vender lotes bloqueados o vencidos, ni desde ubicaciones sin venta.
-- Bolivia es UTC-4. Se asume que el lote se puede vender hasta su fecha de vencimiento inclusive.
CREATE TRIGGER tg_venta_valida
BEFORE INSERT ON movimiento_stock
WHEN NEW.tipo = 'VENTA' AND (
  EXISTS (SELECT 1 FROM lote l WHERE l.id = NEW.lote_id
          AND (l.estado <> 'DISPONIBLE'
               OR l.fecha_vencimiento < date(NEW.fecha_hora, '-4 hours')))
  OR (SELECT permite_venta FROM ubicacion WHERE id = NEW.ubicacion_id) = 0
)
BEGIN
  SELECT RAISE(ABORT, 'Lote o ubicación no habilitados para la venta');
END;

-- El saldo se actualiza en la misma transacción que el movimiento.
CREATE TRIGGER tg_mov_actualiza_existencia
AFTER INSERT ON movimiento_stock
BEGIN
  INSERT INTO existencia (lote_id, ubicacion_id, cantidad)
  SELECT NEW.lote_id, NEW.ubicacion_id, 0
  WHERE NOT EXISTS (SELECT 1 FROM existencia
                    WHERE lote_id = NEW.lote_id AND ubicacion_id = NEW.ubicacion_id);
  UPDATE existencia SET cantidad = cantidad + NEW.cantidad
  WHERE lote_id = NEW.lote_id AND ubicacion_id = NEW.ubicacion_id;
END;

CREATE TRIGGER tg_mov_sin_update BEFORE UPDATE ON movimiento_stock
BEGIN SELECT RAISE(ABORT, 'Los movimientos no se editan'); END;

CREATE TRIGGER tg_mov_sin_delete BEFORE DELETE ON movimiento_stock
BEGIN SELECT RAISE(ABORT, 'Los movimientos no se eliminan'); END;

---------------------------------------------------------------- Consulta FEFO
-- Parámetros: :producto_id y :hoy (fecha local).
--
-- SELECT l.id AS lote_id, e.ubicacion_id, l.numero, l.fecha_vencimiento, e.cantidad
-- FROM lote l
-- JOIN existencia e ON e.lote_id = l.id
-- JOIN ubicacion u  ON u.id = e.ubicacion_id
-- WHERE l.producto_id = :producto_id
--   AND l.estado = 'DISPONIBLE'
--   AND u.permite_venta = 1 AND u.activo = 1
--   AND e.cantidad > 0
--   AND (l.fecha_vencimiento IS NULL OR l.fecha_vencimiento >= :hoy)
-- ORDER BY l.fecha_vencimiento NULLS LAST, l.id, e.ubicacion_id;
