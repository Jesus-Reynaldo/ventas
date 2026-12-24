-- Borrador de diseño: promociones, descuentos y puntos de fidelidad.
-- Se aplica después de 001_catalogo_lotes.sql, con los mismos PRAGMA.
-- Dinero en centavos de Bs. Porcentajes en puntos básicos (10 % = 1000).
-- venta_id y venta_detalle_id no tienen llave foránea aquí porque la venta se define en 003;
-- 003 valida su existencia con triggers. En las migraciones reales se declararán como llaves foráneas.

---------------------------------------------------------------- Clientes

CREATE TABLE cliente (
  id                INTEGER PRIMARY KEY,
  tipo_documento    TEXT NOT NULL,
  numero_documento  TEXT NOT NULL,
  complemento       TEXT NOT NULL DEFAULT '',
  nombre            TEXT NOT NULL,
  telefono          TEXT,
  email             TEXT,
  acepta_programa   INTEGER NOT NULL DEFAULT 0 CHECK (acepta_programa IN (0,1)),
  activo            INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1)),
  UNIQUE (tipo_documento, numero_documento, complemento)
) STRICT;

---------------------------------------------------------------- Promociones

CREATE TABLE promocion (
  id                     INTEGER PRIMARY KEY,
  nombre                 TEXT NOT NULL,
  tipo                   TEXT NOT NULL CHECK (tipo IN
                           ('PORCENTAJE','MONTO_FIJO','VENCIMIENTO_LOTE',  -- Fase 1
                            'NXM','COMBO')),                               -- Fase 2
  porcentaje_pb          INTEGER CHECK (porcentaje_pb BETWEEN 1 AND 9999),
  monto_centavos         INTEGER CHECK (monto_centavos > 0),
  precio_combo_centavos  INTEGER CHECK (precio_combo_centavos > 0),
  lleva                  INTEGER,
  paga                   INTEGER,
  cantidad_minima        INTEGER NOT NULL DEFAULT 1 CHECK (cantidad_minima >= 1),
  solo_clientes          INTEGER NOT NULL DEFAULT 0 CHECK (solo_clientes IN (0,1)),
  vigente_desde          TEXT NOT NULL,   -- fecha local
  vigente_hasta          TEXT,            -- inclusive
  activo                 INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1)),
  CHECK (vigente_hasta IS NULL OR vigente_hasta >= vigente_desde),
  -- Cada tipo usa solo sus campos de beneficio.
  CHECK (CASE tipo
    WHEN 'PORCENTAJE' THEN porcentaje_pb IS NOT NULL AND monto_centavos IS NULL
         AND precio_combo_centavos IS NULL AND lleva IS NULL AND paga IS NULL
    WHEN 'MONTO_FIJO' THEN monto_centavos IS NOT NULL AND porcentaje_pb IS NULL
         AND precio_combo_centavos IS NULL AND lleva IS NULL AND paga IS NULL
    WHEN 'VENCIMIENTO_LOTE' THEN (porcentaje_pb IS NULL) <> (monto_centavos IS NULL)
         AND precio_combo_centavos IS NULL AND lleva IS NULL AND paga IS NULL
    WHEN 'NXM' THEN lleva IS NOT NULL AND paga IS NOT NULL AND paga >= 1 AND lleva > paga
         AND porcentaje_pb IS NULL AND monto_centavos IS NULL AND precio_combo_centavos IS NULL
    WHEN 'COMBO' THEN precio_combo_centavos IS NOT NULL AND porcentaje_pb IS NULL
         AND monto_centavos IS NULL AND lleva IS NULL AND paga IS NULL
  END)
) STRICT;

CREATE TABLE promocion_alcance (
  id                    INTEGER PRIMARY KEY,
  promocion_id          INTEGER NOT NULL REFERENCES promocion(id),
  producto_id           INTEGER REFERENCES producto(id),
  presentacion_id       INTEGER REFERENCES presentacion(id),
  laboratorio_id        INTEGER REFERENCES laboratorio(id),
  categoria_control_id  INTEGER REFERENCES categoria_control(id),
  lote_id               INTEGER REFERENCES lote(id),
  grupo                 INTEGER NOT NULL DEFAULT 1,  -- componente del combo (Fase 2)
  cantidad              INTEGER NOT NULL DEFAULT 1 CHECK (cantidad >= 1),
  CHECK ((producto_id IS NOT NULL) + (presentacion_id IS NOT NULL) + (laboratorio_id IS NOT NULL)
       + (categoria_control_id IS NOT NULL) + (lote_id IS NOT NULL) = 1)
) STRICT;

CREATE TRIGGER tg_alcance_vencimiento
BEFORE INSERT ON promocion_alcance
WHEN (SELECT tipo FROM promocion WHERE id = NEW.promocion_id) = 'VENCIMIENTO_LOTE' AND NEW.lote_id IS NULL
BEGIN SELECT RAISE(ABORT, 'Un descuento por vencimiento se aplica a un lote'); END;

-- El monto fijo es por unidad de una presentación concreta.
CREATE TRIGGER tg_alcance_monto_fijo
BEFORE INSERT ON promocion_alcance
WHEN (SELECT tipo FROM promocion WHERE id = NEW.promocion_id) = 'MONTO_FIJO' AND NEW.presentacion_id IS NULL
BEGIN SELECT RAISE(ABORT, 'Un monto fijo se aplica a una presentación'); END;

CREATE TABLE tope_descuento_rol (
  rol              TEXT PRIMARY KEY,
  max_manual_pb    INTEGER NOT NULL CHECK (max_manual_pb BETWEEN 0 AND 10000),
  puede_autorizar  INTEGER NOT NULL DEFAULT 0 CHECK (puede_autorizar IN (0,1))
) STRICT;
-- Sin filas iniciales: un rol sin fila no puede aplicar descuentos manuales.

---------------------------------------------------------------- Programa de puntos

-- Cada cambio de configuración es una fila nueva (versión).
CREATE TABLE programa_puntos (
  id                       INTEGER PRIMARY KEY,
  vigente_desde            TEXT NOT NULL UNIQUE,   -- fecha_hora UTC
  activo                   INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1)),
  centavos_por_punto       INTEGER NOT NULL DEFAULT 1000 CHECK (centavos_por_punto > 0),
  valor_punto_centavos     INTEGER NOT NULL DEFAULT 10 CHECK (valor_punto_centavos > 0),
  max_canje_pb             INTEGER NOT NULL DEFAULT 5000 CHECK (max_canje_pb BETWEEN 0 AND 10000),
  dias_vencimiento         INTEGER DEFAULT 365 CHECK (dias_vencimiento > 0),  -- NULL: no vencen
  permite_saldo_negativo   INTEGER NOT NULL DEFAULT 1 CHECK (permite_saldo_negativo IN (0,1)),
  canje_incluye_excluidos  INTEGER NOT NULL DEFAULT 0 CHECK (canje_incluye_excluidos IN (0,1))
) STRICT;

-- Categorías que acumulan. Las no listadas quedan excluidas.
CREATE TABLE programa_categoria_acumula (
  programa_id           INTEGER NOT NULL REFERENCES programa_puntos(id),
  categoria_control_id  INTEGER NOT NULL REFERENCES categoria_control(id),
  PRIMARY KEY (programa_id, categoria_control_id)
) STRICT;

CREATE TABLE programa_producto_excluido (
  programa_id  INTEGER NOT NULL REFERENCES programa_puntos(id),
  producto_id  INTEGER NOT NULL REFERENCES producto(id),
  PRIMARY KEY (programa_id, producto_id)
) STRICT;

INSERT INTO programa_puntos (id, vigente_desde) VALUES (1, '2026-01-01 00:00:00');
INSERT INTO programa_categoria_acumula
  SELECT 1, id FROM categoria_control WHERE codigo = 'LIBRE';

CREATE TRIGGER tg_programa_sin_update BEFORE UPDATE ON programa_puntos
BEGIN SELECT RAISE(ABORT, 'La configuración no se edita: cree otra versión'); END;
CREATE TRIGGER tg_programa_sin_delete BEFORE DELETE ON programa_puntos
BEGIN SELECT RAISE(ABORT, 'La configuración no se elimina'); END;

CREATE TABLE cuenta_puntos (
  id          INTEGER PRIMARY KEY,
  cliente_id  INTEGER NOT NULL UNIQUE REFERENCES cliente(id),
  creada_en   TEXT NOT NULL DEFAULT (datetime('now'))
) STRICT;

CREATE TABLE movimiento_puntos (
  id               INTEGER PRIMARY KEY,
  cuenta_id        INTEGER NOT NULL REFERENCES cuenta_puntos(id),
  tipo             TEXT NOT NULL CHECK (tipo IN
                     ('ACUMULACION','CANJE','VENCIMIENTO','AJUSTE',
                      'REVERSO_ACUMULACION','RESTITUCION_CANJE')),
  puntos           INTEGER NOT NULL CHECK (puntos <> 0),
  vence_el         TEXT CHECK (vence_el IS NULL OR vence_el IS date(vence_el)),  -- solo créditos
  programa_id      INTEGER NOT NULL REFERENCES programa_puntos(id),
  venta_id         INTEGER,
  origen_id        INTEGER REFERENCES movimiento_puntos(id),
  motivo           TEXT,
  clave_operacion  TEXT NOT NULL UNIQUE,
  usuario_id       INTEGER NOT NULL REFERENCES usuario(id),
  fecha_hora       TEXT NOT NULL DEFAULT (datetime('now')),
  CHECK (tipo NOT IN ('ACUMULACION','RESTITUCION_CANJE') OR puntos > 0),
  CHECK (tipo NOT IN ('CANJE','VENCIMIENTO','REVERSO_ACUMULACION') OR puntos < 0),
  CHECK (puntos > 0 OR vence_el IS NULL),
  CHECK (tipo <> 'AJUSTE' OR length(trim(coalesce(motivo,''))) > 0)
) STRICT;

CREATE INDEX ix_movp_cuenta ON movimiento_puntos (cuenta_id, fecha_hora, id);

-- Indica qué crédito consume cada débito (FIFO).
CREATE TABLE asignacion_puntos (
  credito_id  INTEGER NOT NULL REFERENCES movimiento_puntos(id),
  debito_id   INTEGER NOT NULL REFERENCES movimiento_puntos(id),
  puntos      INTEGER NOT NULL CHECK (puntos > 0),
  PRIMARY KEY (credito_id, debito_id)
) STRICT;

CREATE VIEW v_credito_puntos AS
SELECT m.id, m.cuenta_id, m.fecha_hora, m.vence_el,
       m.puntos - coalesce((SELECT sum(a.puntos) FROM asignacion_puntos a WHERE a.credito_id = m.id), 0) AS restante
FROM movimiento_puntos m WHERE m.puntos > 0;

-- Débitos aún no cubiertos por ningún crédito: la deuda del cliente.
CREATE VIEW v_debito_pendiente AS
SELECT m.id, m.cuenta_id, m.fecha_hora,
       -m.puntos - coalesce((SELECT sum(a.puntos) FROM asignacion_puntos a WHERE a.debito_id = m.id), 0) AS pendiente
FROM movimiento_puntos m WHERE m.puntos < 0;

CREATE TRIGGER tg_asignacion_valida
BEFORE INSERT ON asignacion_puntos
WHEN NOT EXISTS (
       SELECT 1 FROM v_credito_puntos c JOIN v_debito_pendiente d ON d.cuenta_id = c.cuenta_id
       WHERE c.id = NEW.credito_id AND d.id = NEW.debito_id
         AND c.restante >= NEW.puntos AND d.pendiente >= NEW.puntos)
BEGIN SELECT RAISE(ABORT, 'Asignación inválida: otra cuenta o cantidad excedida'); END;

-- Disponible = créditos no vencidos - deuda. Bolivia es UTC-4.
CREATE TRIGGER tg_canje_con_saldo
BEFORE INSERT ON movimiento_puntos
WHEN NEW.tipo = 'CANJE' AND -NEW.puntos >
     coalesce((SELECT sum(restante) FROM v_credito_puntos
               WHERE cuenta_id = NEW.cuenta_id
                 AND (vence_el IS NULL OR vence_el >= date(NEW.fecha_hora, '-4 hours'))), 0)
   - coalesce((SELECT sum(pendiente) FROM v_debito_pendiente WHERE cuenta_id = NEW.cuenta_id), 0)
BEGIN SELECT RAISE(ABORT, 'Puntos disponibles insuficientes'); END;

CREATE TRIGGER tg_movp_sin_update BEFORE UPDATE ON movimiento_puntos
BEGIN SELECT RAISE(ABORT, 'Los movimientos de puntos no se editan'); END;
CREATE TRIGGER tg_movp_sin_delete BEFORE DELETE ON movimiento_puntos
BEGIN SELECT RAISE(ABORT, 'Los movimientos de puntos no se eliminan'); END;
CREATE TRIGGER tg_asig_sin_update BEFORE UPDATE ON asignacion_puntos
BEGIN SELECT RAISE(ABORT, 'Las asignaciones no se editan'); END;
CREATE TRIGGER tg_asig_sin_delete BEFORE DELETE ON asignacion_puntos
BEGIN SELECT RAISE(ABORT, 'Las asignaciones no se eliminan'); END;

-- Datos de la acumulación de cada venta, para calcular devoluciones parciales.
CREATE TABLE acumulacion_venta (
  venta_id                INTEGER PRIMARY KEY,
  cuenta_id               INTEGER NOT NULL REFERENCES cuenta_puntos(id),
  programa_id             INTEGER NOT NULL REFERENCES programa_puntos(id),
  base_elegible_centavos  INTEGER NOT NULL CHECK (base_elegible_centavos >= 0),
  puntos                  INTEGER NOT NULL CHECK (puntos >= 0)
) STRICT;

---------------------------------------------------------------- Descuentos aplicados
-- Se registran al confirmar la venta. venta_detalle_id NULL solo en el canje de puntos;
-- el descuento manual "al total" se guarda repartido por línea.

CREATE TABLE descuento_aplicado (
  id                    INTEGER PRIMARY KEY,
  venta_id              INTEGER NOT NULL,
  venta_detalle_id      INTEGER,
  lote_id               INTEGER REFERENCES lote(id),  -- tramo de la línea; NULL = línea completa
  origen                TEXT NOT NULL CHECK (origen IN ('PROMOCION','MANUAL','PUNTOS')),
  promocion_id          INTEGER REFERENCES promocion(id),
  movimiento_puntos_id  INTEGER REFERENCES movimiento_puntos(id),
  descripcion           TEXT NOT NULL,               -- copia del texto aplicado
  monto_centavos        INTEGER NOT NULL CHECK (monto_centavos > 0),
  motivo                TEXT,
  usuario_id            INTEGER NOT NULL REFERENCES usuario(id),
  autorizado_por        INTEGER REFERENCES usuario(id),
  CHECK (CASE origen
    WHEN 'PROMOCION' THEN promocion_id IS NOT NULL AND movimiento_puntos_id IS NULL
         AND venta_detalle_id IS NOT NULL
    WHEN 'MANUAL' THEN promocion_id IS NULL AND movimiento_puntos_id IS NULL
         AND length(trim(coalesce(motivo,''))) > 0
    WHEN 'PUNTOS' THEN promocion_id IS NULL AND movimiento_puntos_id IS NOT NULL
         AND venta_detalle_id IS NULL AND lote_id IS NULL
  END)
) STRICT;

CREATE INDEX ix_desc_venta ON descuento_aplicado (venta_id);

-- No acumulación: un descuento manual y una promoción no pueden coincidir en una línea o tramo.
-- En una línea, un registro sin lote cubre la línea completa.
CREATE TRIGGER tg_descuento_no_acumulable
BEFORE INSERT ON descuento_aplicado
WHEN NEW.origen <> 'PUNTOS' AND EXISTS (
  SELECT 1 FROM descuento_aplicado d
  WHERE d.venta_id = NEW.venta_id AND d.origen <> 'PUNTOS'
    AND (d.venta_detalle_id IS NULL OR NEW.venta_detalle_id IS NULL
         OR (d.venta_detalle_id = NEW.venta_detalle_id
             AND (d.lote_id IS NULL OR NEW.lote_id IS NULL OR d.lote_id = NEW.lote_id))))
BEGIN SELECT RAISE(ABORT, 'Las promociones y descuentos manuales no se acumulan'); END;

CREATE UNIQUE INDEX ux_desc_puntos ON descuento_aplicado (venta_id) WHERE origen = 'PUNTOS';

CREATE TRIGGER tg_desc_sin_update BEFORE UPDATE ON descuento_aplicado
BEGIN SELECT RAISE(ABORT, 'Los descuentos aplicados no se editan'); END;
CREATE TRIGGER tg_desc_sin_delete BEFORE DELETE ON descuento_aplicado
BEGIN SELECT RAISE(ABORT, 'Los descuentos aplicados no se eliminan'); END;

-- Una promoción ya usada conserva sus condiciones; solo se puede cerrar o desactivar.
CREATE TRIGGER tg_promocion_usada
BEFORE UPDATE OF tipo, porcentaje_pb, monto_centavos, precio_combo_centavos, lleva, paga,
                 cantidad_minima, solo_clientes, vigente_desde ON promocion
WHEN EXISTS (SELECT 1 FROM descuento_aplicado WHERE promocion_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'La promoción ya fue usada: cree una nueva'); END;
