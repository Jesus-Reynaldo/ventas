-- Borrador de diseño: ventas, caja, stock por lote, medios de pago y devoluciones.
-- Se aplica después de 001 y 002, con los mismos PRAGMA (foreign_keys y recursive_triggers = ON).
-- Dinero en centavos. Fechas locales (Bolivia, UTC-4) con date(fecha_hora, '-4 hours').
-- Solo se guardan ventas confirmadas; el carrito vive en la aplicación.
--
-- Orden de inserción de una venta, todo en una transacción BEGIN IMMEDIATE:
--   1. venta  2. venta_detalle  3. movimiento_stock (VENTA, referencia VENTA_DETALLE)
--   4. venta_detalle_lote  5. pago  6. descuento_aplicado
--   7. movimiento_puntos, asignacion_puntos y acumulacion_venta
--   8. SELECT * FROM v_venta_descuadre WHERE venta_id = ?  -> debe estar vacío; si no, ROLLBACK.
-- Con 004 la venta de productos con receta además requiere dispensacion, venta_retiro y asiento_libro.

-- Rol del usuario; el módulo de usuarios lo detallará.
ALTER TABLE usuario ADD COLUMN rol TEXT NOT NULL DEFAULT 'CAJERO';

---------------------------------------------------------------- Caja

CREATE TABLE punto_venta (
  id      INTEGER PRIMARY KEY,
  nombre  TEXT NOT NULL UNIQUE COLLATE NOCASE,
  activo  INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1))
) STRICT;

CREATE TABLE medio_pago (
  id                  INTEGER PRIMARY KEY,
  codigo              TEXT NOT NULL UNIQUE,
  nombre              TEXT NOT NULL,
  es_efectivo         INTEGER NOT NULL CHECK (es_efectivo IN (0,1)),
  requiere_referencia INTEGER NOT NULL CHECK (requiere_referencia IN (0,1)),
  codigo_siat         INTEGER,   -- se completará con el catálogo de SIAT; no se asume ninguno
  activo              INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1))
) STRICT;

INSERT INTO medio_pago (codigo, nombre, es_efectivo, requiere_referencia) VALUES
  ('EFECTIVO',      'Efectivo',      1, 0),
  ('TARJETA',       'Tarjeta',       0, 1),
  ('QR',            'QR',            0, 1),
  ('TRANSFERENCIA', 'Transferencia', 0, 1);

CREATE TABLE turno_caja (
  id                          INTEGER PRIMARY KEY,
  punto_venta_id              INTEGER NOT NULL REFERENCES punto_venta(id),
  usuario_id                  INTEGER NOT NULL REFERENCES usuario(id),
  abierto_en                  TEXT NOT NULL DEFAULT (datetime('now')),
  apertura_centavos           INTEGER NOT NULL CHECK (apertura_centavos >= 0),
  estado                      TEXT NOT NULL DEFAULT 'ABIERTO' CHECK (estado IN ('ABIERTO','CERRADO')),
  cerrado_en                  TEXT,
  cerrado_por                 INTEGER REFERENCES usuario(id),
  esperado_efectivo_centavos  INTEGER,
  contado_efectivo_centavos   INTEGER CHECK (contado_efectivo_centavos >= 0),
  diferencia_centavos         INTEGER,
  observacion                 TEXT,
  CHECK ((estado = 'ABIERTO' AND cerrado_en IS NULL AND cerrado_por IS NULL
          AND esperado_efectivo_centavos IS NULL AND contado_efectivo_centavos IS NULL
          AND diferencia_centavos IS NULL)
      OR (estado = 'CERRADO' AND cerrado_en IS NOT NULL AND cerrado_por IS NOT NULL
          AND esperado_efectivo_centavos IS NOT NULL AND contado_efectivo_centavos IS NOT NULL
          AND diferencia_centavos = contado_efectivo_centavos - esperado_efectivo_centavos)),
  CHECK (diferencia_centavos IS NULL OR diferencia_centavos = 0
         OR length(trim(coalesce(observacion,''))) > 0)
) STRICT;

CREATE UNIQUE INDEX ux_turno_abierto_punto   ON turno_caja (punto_venta_id) WHERE estado = 'ABIERTO';
CREATE UNIQUE INDEX ux_turno_abierto_usuario ON turno_caja (usuario_id)     WHERE estado = 'ABIERTO';

-- Ingresos y egresos de efectivo que no son ventas.
CREATE TABLE movimiento_caja (
  id              INTEGER PRIMARY KEY,
  turno_id        INTEGER NOT NULL REFERENCES turno_caja(id),
  tipo            TEXT NOT NULL CHECK (tipo IN ('INGRESO','RETIRO','GASTO')),
  monto_centavos  INTEGER NOT NULL CHECK (monto_centavos > 0),
  motivo          TEXT NOT NULL CHECK (length(trim(motivo)) > 0),
  usuario_id      INTEGER NOT NULL REFERENCES usuario(id),
  autorizado_por  INTEGER REFERENCES usuario(id),
  fecha_hora      TEXT NOT NULL DEFAULT (datetime('now'))
) STRICT;

---------------------------------------------------------------- Ventas

CREATE TABLE venta (
  id                          INTEGER PRIMARY KEY,
  punto_venta_id              INTEGER NOT NULL REFERENCES punto_venta(id),
  numero                      INTEGER NOT NULL CHECK (numero > 0),   -- correlativo interno, no fiscal
  turno_id                    INTEGER NOT NULL REFERENCES turno_caja(id),
  usuario_id                  INTEGER NOT NULL REFERENCES usuario(id),
  cliente_id                  INTEGER REFERENCES cliente(id),
  programa_id                 INTEGER REFERENCES programa_puntos(id),  -- versión usada; NULL sin programa
  fecha_hora                  TEXT NOT NULL DEFAULT (datetime('now')),
  fecha_local                 TEXT NOT NULL,
  estado                      TEXT NOT NULL DEFAULT 'COMPLETADA' CHECK (estado IN ('COMPLETADA','ANULADA')),
  bruto_centavos              INTEGER NOT NULL CHECK (bruto_centavos >= 0),
  descuento_lineas_centavos   INTEGER NOT NULL CHECK (descuento_lineas_centavos >= 0),
  descuento_adicional_centavos INTEGER NOT NULL CHECK (descuento_adicional_centavos >= 0),
  total_centavos              INTEGER NOT NULL CHECK (total_centavos >= 0),
  clave_operacion             TEXT NOT NULL UNIQUE,
  UNIQUE (punto_venta_id, numero),
  CHECK (fecha_local = date(fecha_hora, '-4 hours')),
  CHECK (total_centavos = bruto_centavos - descuento_lineas_centavos - descuento_adicional_centavos),
  CHECK (programa_id IS NULL OR cliente_id IS NOT NULL)
) STRICT;

CREATE INDEX ix_venta_turno ON venta (turno_id);
CREATE INDEX ix_venta_cliente ON venta (cliente_id);
CREATE INDEX ix_venta_fecha ON venta (fecha_local);

CREATE TABLE venta_detalle (
  id                        INTEGER PRIMARY KEY,
  venta_id                  INTEGER NOT NULL REFERENCES venta(id),
  linea                     INTEGER NOT NULL CHECK (linea > 0),
  presentacion_id           INTEGER NOT NULL REFERENCES presentacion(id),
  producto_id               INTEGER NOT NULL REFERENCES producto(id),
  precio_presentacion_id    INTEGER NOT NULL REFERENCES precio_presentacion(id),
  descripcion               TEXT NOT NULL,        -- copia del nombre al vender
  factor                    INTEGER NOT NULL CHECK (factor >= 1),
  cantidad                  INTEGER NOT NULL CHECK (cantidad >= 1),       -- en la presentación vendida
  cantidad_base             INTEGER NOT NULL CHECK (cantidad_base >= 1),
  precio_unitario_centavos  INTEGER NOT NULL CHECK (precio_unitario_centavos > 0),
  bruto_centavos            INTEGER NOT NULL CHECK (bruto_centavos > 0),
  descuento_centavos        INTEGER NOT NULL CHECK (descuento_centavos >= 0),
  neto_centavos             INTEGER NOT NULL CHECK (neto_centavos >= 0),
  categoria_control_id      INTEGER NOT NULL REFERENCES categoria_control(id),
  es_antimicrobiano         INTEGER NOT NULL CHECK (es_antimicrobiano IN (0,1)),
  elegible_puntos           INTEGER NOT NULL CHECK (elegible_puntos IN (0,1)),
  canje_asignado_centavos   INTEGER NOT NULL DEFAULT 0 CHECK (canje_asignado_centavos >= 0),
  UNIQUE (venta_id, linea),
  CHECK (cantidad_base = cantidad * factor),
  CHECK (bruto_centavos = cantidad * precio_unitario_centavos),
  CHECK (neto_centavos = bruto_centavos - descuento_centavos),
  CHECK (canje_asignado_centavos <= neto_centavos)
) STRICT;

CREATE INDEX ix_detalle_producto ON venta_detalle (producto_id);

-- Tramo de una línea servido por un lote; cada tramo tiene su movimiento de stock.
CREATE TABLE venta_detalle_lote (
  id                  INTEGER PRIMARY KEY,
  venta_detalle_id    INTEGER NOT NULL REFERENCES venta_detalle(id),
  lote_id             INTEGER NOT NULL REFERENCES lote(id),
  ubicacion_id        INTEGER NOT NULL REFERENCES ubicacion(id),
  cantidad_base       INTEGER NOT NULL CHECK (cantidad_base >= 1),
  movimiento_stock_id INTEGER NOT NULL UNIQUE REFERENCES movimiento_stock(id),
  excepcion_fefo      INTEGER NOT NULL DEFAULT 0 CHECK (excepcion_fefo IN (0,1)),
  motivo_excepcion    TEXT,
  autorizado_por      INTEGER REFERENCES usuario(id),
  UNIQUE (venta_detalle_id, lote_id, ubicacion_id),
  CHECK (excepcion_fefo = 0 OR (length(trim(coalesce(motivo_excepcion,''))) > 0 AND autorizado_por IS NOT NULL))
) STRICT;

CREATE TABLE pago (
  id                 INTEGER PRIMARY KEY,
  venta_id           INTEGER NOT NULL REFERENCES venta(id),
  medio_pago_id      INTEGER NOT NULL REFERENCES medio_pago(id),
  monto_centavos     INTEGER NOT NULL CHECK (monto_centavos > 0),     -- aplicado a la venta
  entregado_centavos INTEGER NOT NULL,                                 -- recibido; en efectivo puede ser mayor
  referencia         TEXT,
  CHECK (entregado_centavos >= monto_centavos)
) STRICT;

CREATE INDEX ix_pago_venta ON pago (venta_id);

---------------------------------------------------------------- Devoluciones y anulaciones

CREATE TABLE devolucion (
  id                     INTEGER PRIMARY KEY,
  venta_id               INTEGER NOT NULL REFERENCES venta(id),
  tipo                   TEXT NOT NULL CHECK (tipo IN ('DEVOLUCION','ANULACION')),
  turno_id               INTEGER NOT NULL REFERENCES turno_caja(id),
  usuario_id             INTEGER NOT NULL REFERENCES usuario(id),
  autorizado_por         INTEGER REFERENCES usuario(id),
  fecha_hora             TEXT NOT NULL DEFAULT (datetime('now')),
  motivo                 TEXT NOT NULL CHECK (length(trim(motivo)) > 0),
  neto_devuelto_centavos INTEGER NOT NULL CHECK (neto_devuelto_centavos >= 0),  -- antes del canje
  puntos_restituidos     INTEGER NOT NULL DEFAULT 0 CHECK (puntos_restituidos >= 0),
  puntos_revertidos      INTEGER NOT NULL DEFAULT 0 CHECK (puntos_revertidos >= 0),
  reembolso_centavos     INTEGER NOT NULL CHECK (reembolso_centavos >= 0),
  medio_pago_id          INTEGER REFERENCES medio_pago(id),
  referencia             TEXT,
  clave_operacion        TEXT NOT NULL UNIQUE,
  CHECK (reembolso_centavos = 0 OR medio_pago_id IS NOT NULL)
) STRICT;

CREATE INDEX ix_devolucion_venta ON devolucion (venta_id);

CREATE TABLE devolucion_detalle (
  id                INTEGER PRIMARY KEY,
  devolucion_id     INTEGER NOT NULL REFERENCES devolucion(id),
  venta_detalle_id  INTEGER NOT NULL REFERENCES venta_detalle(id),
  cantidad          INTEGER NOT NULL CHECK (cantidad >= 1),
  cantidad_base     INTEGER NOT NULL CHECK (cantidad_base >= 1),
  UNIQUE (devolucion_id, venta_detalle_id)
) STRICT;

-- Lo devuelto entra a una ubicación sin venta hasta su revisión.
CREATE TABLE devolucion_detalle_lote (
  id                    INTEGER PRIMARY KEY,
  devolucion_detalle_id INTEGER NOT NULL REFERENCES devolucion_detalle(id),
  venta_detalle_lote_id INTEGER NOT NULL REFERENCES venta_detalle_lote(id),
  ubicacion_id          INTEGER NOT NULL REFERENCES ubicacion(id),
  cantidad_base         INTEGER NOT NULL CHECK (cantidad_base >= 1),
  movimiento_stock_id   INTEGER NOT NULL UNIQUE REFERENCES movimiento_stock(id),
  UNIQUE (devolucion_detalle_id, venta_detalle_lote_id)
) STRICT;

-- Trazabilidad de los puntos con la devolución que los movió.
ALTER TABLE movimiento_puntos ADD COLUMN devolucion_id INTEGER REFERENCES devolucion(id);

---------------------------------------------------------------- Vistas de control

-- Efectivo esperado en caja de un turno.
CREATE VIEW v_turno_efectivo AS
SELECT t.id AS turno_id,
  t.apertura_centavos
  + coalesce((SELECT sum(p.monto_centavos)
              FROM pago p JOIN venta v ON v.id = p.venta_id JOIN medio_pago m ON m.id = p.medio_pago_id
              WHERE v.turno_id = t.id AND m.es_efectivo = 1), 0)
  + coalesce((SELECT sum(CASE c.tipo WHEN 'INGRESO' THEN c.monto_centavos ELSE -c.monto_centavos END)
              FROM movimiento_caja c WHERE c.turno_id = t.id), 0)
  - coalesce((SELECT sum(d.reembolso_centavos)
              FROM devolucion d JOIN medio_pago m ON m.id = d.medio_pago_id
              WHERE d.turno_id = t.id AND m.es_efectivo = 1), 0) AS esperado_centavos
FROM turno_caja t;

-- Cobros y reembolsos por medio de pago en cada turno.
CREATE VIEW v_turno_por_medio AS
SELECT turno_id, medio_pago_id, sum(cobrado) AS cobrado_centavos, sum(reembolsado) AS reembolsado_centavos
FROM (
  SELECT v.turno_id, p.medio_pago_id, p.monto_centavos AS cobrado, 0 AS reembolsado
  FROM pago p JOIN venta v ON v.id = p.venta_id
  UNION ALL
  SELECT d.turno_id, d.medio_pago_id, 0, d.reembolso_centavos
  FROM devolucion d WHERE d.medio_pago_id IS NOT NULL
) GROUP BY turno_id, medio_pago_id;

-- Inconsistencias que la aplicación debe resolver antes de confirmar la transacción.
CREATE VIEW v_venta_descuadre_base AS
SELECT v.id AS venta_id, 'BRUTO_NO_COINCIDE' AS problema, NULL AS detalle_id
FROM venta v
WHERE v.bruto_centavos <> coalesce((SELECT sum(bruto_centavos) FROM venta_detalle WHERE venta_id = v.id), 0)
UNION ALL
SELECT v.id, 'DESCUENTO_LINEAS_NO_COINCIDE', NULL
FROM venta v
WHERE v.descuento_lineas_centavos <> coalesce((SELECT sum(descuento_centavos) FROM venta_detalle WHERE venta_id = v.id), 0)
UNION ALL
SELECT d.venta_id, 'DESCUENTO_DE_LINEA_NO_COINCIDE', d.id
FROM venta_detalle d
WHERE d.descuento_centavos <> coalesce((SELECT sum(monto_centavos) FROM descuento_aplicado
                                         WHERE venta_detalle_id = d.id), 0)
UNION ALL
SELECT v.id, 'DESCUENTO_ADICIONAL_NO_COINCIDE', NULL
FROM venta v
WHERE v.descuento_adicional_centavos <> coalesce((SELECT sum(monto_centavos) FROM descuento_aplicado
                                                  WHERE venta_id = v.id AND venta_detalle_id IS NULL), 0)
UNION ALL
SELECT v.id, 'REPARTO_DE_CANJE_NO_COINCIDE', NULL
FROM venta v
WHERE coalesce((SELECT sum(canje_asignado_centavos) FROM venta_detalle WHERE venta_id = v.id), 0)
   <> coalesce((SELECT sum(monto_centavos) FROM descuento_aplicado WHERE venta_id = v.id AND origen = 'PUNTOS'), 0)
UNION ALL
SELECT v.id, 'VALOR_DE_CANJE_NO_COINCIDE', NULL
FROM venta v
JOIN descuento_aplicado a ON a.venta_id = v.id AND a.origen = 'PUNTOS'
JOIN movimiento_puntos m ON m.id = a.movimiento_puntos_id
JOIN programa_puntos p ON p.id = v.programa_id
WHERE a.monto_centavos <> -m.puntos * p.valor_punto_centavos
UNION ALL
SELECT v.id, 'CANJE_SOBRE_EL_TOPE', NULL
FROM venta v
JOIN programa_puntos p ON p.id = v.programa_id
JOIN descuento_aplicado a ON a.venta_id = v.id AND a.origen = 'PUNTOS'
WHERE a.monto_centavos * 10000 > p.max_canje_pb * coalesce((
        SELECT sum(d.neto_centavos) FROM venta_detalle d
        WHERE d.venta_id = v.id AND (d.elegible_puntos = 1 OR p.canje_incluye_excluidos = 1)), 0)
UNION ALL
SELECT v.id, 'ACUMULACION_NO_COINCIDE', NULL
FROM venta v
JOIN programa_puntos p ON p.id = v.programa_id
LEFT JOIN acumulacion_venta a ON a.venta_id = v.id
WHERE a.venta_id IS NULL
   OR a.base_elegible_centavos <> coalesce((SELECT sum(d.neto_centavos - d.canje_asignado_centavos)
                                            FROM venta_detalle d WHERE d.venta_id = v.id AND d.elegible_puntos = 1), 0)
   OR a.puntos <> a.base_elegible_centavos / p.centavos_por_punto
UNION ALL
SELECT d.venta_id, 'LOTES_NO_COINCIDEN_CON_LA_LINEA', d.id
FROM venta_detalle d
WHERE d.cantidad_base <> coalesce((SELECT sum(cantidad_base) FROM venta_detalle_lote WHERE venta_detalle_id = d.id), 0)
UNION ALL
SELECT v.id, 'PAGOS_NO_CUBREN_EL_TOTAL', NULL
FROM venta v
WHERE v.total_centavos <> coalesce((SELECT sum(monto_centavos) FROM pago WHERE venta_id = v.id), 0)
UNION ALL
SELECT dv.venta_id, 'DEVOLUCION_SIN_LOTES_COMPLETOS', dd.venta_detalle_id
FROM devolucion_detalle dd JOIN devolucion dv ON dv.id = dd.devolucion_id
WHERE dd.cantidad_base <> coalesce((SELECT sum(cantidad_base) FROM devolucion_detalle_lote
                                    WHERE devolucion_detalle_id = dd.id), 0)
UNION ALL
SELECT dv.venta_id, 'ANULACION_NO_CUBRE_LA_VENTA', NULL
FROM devolucion dv
WHERE dv.tipo = 'ANULACION'
  AND EXISTS (SELECT 1 FROM venta_detalle d WHERE d.venta_id = dv.venta_id
              AND d.cantidad <> coalesce((SELECT sum(dd.cantidad) FROM devolucion_detalle dd
                                          WHERE dd.devolucion_id = dv.id AND dd.venta_detalle_id = d.id), 0));

-- Vista que consulta la aplicación. 004 la reemplaza para sumar los controles de recetas y libros.
CREATE VIEW v_venta_descuadre AS
SELECT venta_id, problema, detalle_id FROM v_venta_descuadre_base;

---------------------------------------------------------------- Triggers: caja

CREATE TRIGGER tg_turno_identidad BEFORE UPDATE OF punto_venta_id, usuario_id, abierto_en, apertura_centavos ON turno_caja
WHEN NEW.punto_venta_id <> OLD.punto_venta_id OR NEW.usuario_id <> OLD.usuario_id
  OR NEW.abierto_en <> OLD.abierto_en OR NEW.apertura_centavos <> OLD.apertura_centavos
BEGIN SELECT RAISE(ABORT, 'Los datos de apertura del turno no se modifican'); END;

CREATE TRIGGER tg_turno_cerrado_final BEFORE UPDATE ON turno_caja
WHEN OLD.estado = 'CERRADO'
BEGIN SELECT RAISE(ABORT, 'Un turno cerrado no se modifica'); END;

CREATE TRIGGER tg_turno_cierre BEFORE UPDATE ON turno_caja
WHEN OLD.estado = 'ABIERTO' AND NEW.estado = 'CERRADO'
 AND NEW.esperado_efectivo_centavos IS NOT (SELECT esperado_centavos FROM v_turno_efectivo WHERE turno_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'El efectivo esperado no coincide con el calculado'); END;

CREATE TRIGGER tg_turno_sin_delete BEFORE DELETE ON turno_caja
BEGIN SELECT RAISE(ABORT, 'Los turnos no se eliminan'); END;

CREATE TRIGGER tg_movcaja_turno_abierto BEFORE INSERT ON movimiento_caja
WHEN NOT EXISTS (SELECT 1 FROM turno_caja WHERE id = NEW.turno_id AND estado = 'ABIERTO')
BEGIN SELECT RAISE(ABORT, 'El turno no está abierto'); END;

CREATE TRIGGER tg_movcaja_sin_update BEFORE UPDATE ON movimiento_caja
BEGIN SELECT RAISE(ABORT, 'Los movimientos de caja no se editan'); END;
CREATE TRIGGER tg_movcaja_sin_delete BEFORE DELETE ON movimiento_caja
BEGIN SELECT RAISE(ABORT, 'Los movimientos de caja no se eliminan'); END;

---------------------------------------------------------------- Triggers: venta

CREATE TRIGGER tg_venta_turno BEFORE INSERT ON venta
WHEN NOT EXISTS (SELECT 1 FROM turno_caja
                 WHERE id = NEW.turno_id AND estado = 'ABIERTO'
                   AND punto_venta_id = NEW.punto_venta_id AND usuario_id = NEW.usuario_id)
BEGIN SELECT RAISE(ABORT, 'No hay un turno abierto de este usuario en este punto de venta'); END;

CREATE TRIGGER tg_venta_update BEFORE UPDATE ON venta
WHEN NOT (OLD.estado = 'COMPLETADA' AND NEW.estado = 'ANULADA'
  AND NEW.id IS OLD.id AND NEW.punto_venta_id IS OLD.punto_venta_id AND NEW.numero IS OLD.numero
  AND NEW.turno_id IS OLD.turno_id AND NEW.usuario_id IS OLD.usuario_id AND NEW.cliente_id IS OLD.cliente_id
  AND NEW.programa_id IS OLD.programa_id AND NEW.fecha_hora IS OLD.fecha_hora AND NEW.fecha_local IS OLD.fecha_local
  AND NEW.bruto_centavos IS OLD.bruto_centavos AND NEW.descuento_lineas_centavos IS OLD.descuento_lineas_centavos
  AND NEW.descuento_adicional_centavos IS OLD.descuento_adicional_centavos
  AND NEW.total_centavos IS OLD.total_centavos AND NEW.clave_operacion IS OLD.clave_operacion)
BEGIN SELECT RAISE(ABORT, 'Una venta solo puede pasar de COMPLETADA a ANULADA'); END;

CREATE TRIGGER tg_venta_anulada_con_devolucion BEFORE UPDATE OF estado ON venta
WHEN NEW.estado = 'ANULADA'
 AND NOT EXISTS (SELECT 1 FROM devolucion WHERE venta_id = OLD.id AND tipo = 'ANULACION')
BEGIN SELECT RAISE(ABORT, 'Registre primero la anulación con sus devoluciones'); END;

CREATE TRIGGER tg_venta_sin_delete BEFORE DELETE ON venta
BEGIN SELECT RAISE(ABORT, 'Las ventas no se eliminan'); END;

-- Línea: coherencia con catálogo, precio y elegibilidad para puntos.
CREATE TRIGGER tg_detalle_catalogo BEFORE INSERT ON venta_detalle
WHEN NOT EXISTS (
       SELECT 1 FROM presentacion p JOIN producto pr ON pr.id = p.producto_id
       WHERE p.id = NEW.presentacion_id AND p.producto_id = NEW.producto_id AND p.factor = NEW.factor
         AND p.se_vende = 1 AND p.activo = 1 AND pr.activo = 1
         AND pr.categoria_control_id = NEW.categoria_control_id
         AND pr.es_antimicrobiano = NEW.es_antimicrobiano)
  OR NOT EXISTS (
       SELECT 1 FROM precio_presentacion
       WHERE id = NEW.precio_presentacion_id AND presentacion_id = NEW.presentacion_id
         AND precio_centavos = NEW.precio_unitario_centavos)
BEGIN SELECT RAISE(ABORT, 'La línea no coincide con el catálogo, el factor o el precio vigente'); END;

CREATE TRIGGER tg_detalle_elegibilidad BEFORE INSERT ON venta_detalle
WHEN NEW.elegible_puntos <> coalesce((
       SELECT CASE WHEN v.programa_id IS NOT NULL AND pp.activo = 1 AND NEW.es_antimicrobiano = 0
         AND EXISTS (SELECT 1 FROM programa_categoria_acumula c
                     WHERE c.programa_id = v.programa_id AND c.categoria_control_id = NEW.categoria_control_id)
         AND NOT EXISTS (SELECT 1 FROM programa_producto_excluido e
                         WHERE e.programa_id = v.programa_id AND e.producto_id = NEW.producto_id)
         THEN 1 ELSE 0 END
       FROM venta v LEFT JOIN programa_puntos pp ON pp.id = v.programa_id WHERE v.id = NEW.venta_id), -1)
BEGIN SELECT RAISE(ABORT, 'La elegibilidad para puntos no coincide con la configuración'); END;

CREATE TRIGGER tg_detalle_canje BEFORE INSERT ON venta_detalle
WHEN NEW.canje_asignado_centavos > 0 AND NEW.elegible_puntos = 0 AND coalesce((
       SELECT pp.canje_incluye_excluidos FROM venta v JOIN programa_puntos pp ON pp.id = v.programa_id
       WHERE v.id = NEW.venta_id), 0) = 0
BEGIN SELECT RAISE(ABORT, 'El canje no puede recaer en productos no elegibles'); END;

CREATE TRIGGER tg_detalle_sin_update BEFORE UPDATE ON venta_detalle
BEGIN SELECT RAISE(ABORT, 'Las líneas de venta no se editan'); END;
CREATE TRIGGER tg_detalle_sin_delete BEFORE DELETE ON venta_detalle
BEGIN SELECT RAISE(ABORT, 'Las líneas de venta no se eliminan'); END;

-- Tramo por lote: debe corresponder a su movimiento de stock y al producto de la línea.
CREATE TRIGGER tg_tramo_valido BEFORE INSERT ON venta_detalle_lote
WHEN NOT EXISTS (
       SELECT 1 FROM movimiento_stock m
       JOIN venta_detalle d ON d.id = NEW.venta_detalle_id
       JOIN lote l ON l.id = NEW.lote_id
       WHERE m.id = NEW.movimiento_stock_id AND m.tipo = 'VENTA'
         AND m.lote_id = NEW.lote_id AND m.ubicacion_id = NEW.ubicacion_id
         AND m.cantidad = -NEW.cantidad_base
         AND m.referencia_tipo = 'VENTA_DETALLE' AND m.referencia_id = NEW.venta_detalle_id
         AND l.producto_id = d.producto_id)
BEGIN SELECT RAISE(ABORT, 'El tramo no coincide con su movimiento de stock o con el producto'); END;

CREATE TRIGGER tg_tramo_no_excede BEFORE INSERT ON venta_detalle_lote
WHEN coalesce((SELECT sum(cantidad_base) FROM venta_detalle_lote WHERE venta_detalle_id = NEW.venta_detalle_id), 0)
     + NEW.cantidad_base > (SELECT cantidad_base FROM venta_detalle WHERE id = NEW.venta_detalle_id)
BEGIN SELECT RAISE(ABORT, 'Los lotes exceden la cantidad de la línea'); END;

CREATE TRIGGER tg_tramo_sin_update BEFORE UPDATE ON venta_detalle_lote
BEGIN SELECT RAISE(ABORT, 'Los tramos de lote no se editan'); END;
CREATE TRIGGER tg_tramo_sin_delete BEFORE DELETE ON venta_detalle_lote
BEGIN SELECT RAISE(ABORT, 'Los tramos de lote no se eliminan'); END;

-- Pagos: el efectivo puede entregar más que el monto; los demás medios, no.
CREATE TRIGGER tg_pago_valido BEFORE INSERT ON pago
WHEN EXISTS (SELECT 1 FROM medio_pago m WHERE m.id = NEW.medio_pago_id
             AND (m.activo = 0
                  OR (m.es_efectivo = 0 AND NEW.entregado_centavos <> NEW.monto_centavos)
                  OR (m.requiere_referencia = 1 AND length(trim(coalesce(NEW.referencia,''))) = 0)))
BEGIN SELECT RAISE(ABORT, 'Medio de pago inactivo, sin referencia o con monto entregado incorrecto'); END;

CREATE TRIGGER tg_pago_sin_update BEFORE UPDATE ON pago
BEGIN SELECT RAISE(ABORT, 'Los pagos no se editan'); END;
CREATE TRIGGER tg_pago_sin_delete BEFORE DELETE ON pago
BEGIN SELECT RAISE(ABORT, 'Los pagos no se eliminan'); END;

---------------------------------------------------------------- Triggers: descuentos y puntos (tablas de 002)

CREATE TRIGGER tg_desc_integridad BEFORE INSERT ON descuento_aplicado
WHEN NOT EXISTS (SELECT 1 FROM venta WHERE id = NEW.venta_id)
  OR (NEW.venta_detalle_id IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM venta_detalle WHERE id = NEW.venta_detalle_id AND venta_id = NEW.venta_id))
BEGIN SELECT RAISE(ABORT, 'El descuento no corresponde a una venta o línea existente'); END;

-- El descuento manual se guarda siempre en una línea. Uno "al total" se reparte entre las líneas
-- al confirmar la venta; así reduce el neto de cada línea y la base de los puntos.
CREATE TRIGGER tg_desc_manual_en_linea BEFORE INSERT ON descuento_aplicado
WHEN NEW.origen = 'MANUAL' AND NEW.venta_detalle_id IS NULL
BEGIN SELECT RAISE(ABORT, 'El descuento manual se registra por línea'); END;

-- Tope por rol (0 % si el rol no está configurado); superarlo exige autorización de otro usuario con tope suficiente.
CREATE TRIGGER tg_desc_manual_autorizacion BEFORE INSERT ON descuento_aplicado
WHEN NEW.origen = 'MANUAL'
 AND NEW.monto_centavos * 10000 > coalesce((SELECT t.max_manual_pb FROM usuario u
                                            JOIN tope_descuento_rol t ON t.rol = u.rol
                                            WHERE u.id = NEW.usuario_id), 0)
      * (CASE WHEN NEW.venta_detalle_id IS NULL
              THEN (SELECT bruto_centavos FROM venta WHERE id = NEW.venta_id)
              ELSE (SELECT bruto_centavos FROM venta_detalle WHERE id = NEW.venta_detalle_id) END)
 AND NOT (NEW.autorizado_por IS NOT NULL AND NEW.autorizado_por <> NEW.usuario_id
          AND EXISTS (SELECT 1 FROM usuario a JOIN tope_descuento_rol t ON t.rol = a.rol
                      WHERE a.id = NEW.autorizado_por AND t.puede_autorizar = 1
                        AND NEW.monto_centavos * 10000 <= t.max_manual_pb
                            * (CASE WHEN NEW.venta_detalle_id IS NULL
                                    THEN (SELECT bruto_centavos FROM venta WHERE id = NEW.venta_id)
                                    ELSE (SELECT bruto_centavos FROM venta_detalle WHERE id = NEW.venta_detalle_id) END)))
BEGIN SELECT RAISE(ABORT, 'Descuento manual sin tope suficiente: requiere autorización de un rol superior'); END;

CREATE TRIGGER tg_movp_venta_existe BEFORE INSERT ON movimiento_puntos
WHEN NEW.venta_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM venta WHERE id = NEW.venta_id)
BEGIN SELECT RAISE(ABORT, 'La venta del movimiento de puntos no existe'); END;

CREATE TRIGGER tg_acumventa_venta_existe BEFORE INSERT ON acumulacion_venta
WHEN NOT EXISTS (SELECT 1 FROM venta WHERE id = NEW.venta_id AND programa_id IS NEW.programa_id)
BEGIN SELECT RAISE(ABORT, 'La acumulación no coincide con la venta o su programa'); END;

---------------------------------------------------------------- Triggers: devoluciones

CREATE TRIGGER tg_dev_turno BEFORE INSERT ON devolucion
WHEN NOT EXISTS (SELECT 1 FROM turno_caja WHERE id = NEW.turno_id AND estado = 'ABIERTO' AND usuario_id = NEW.usuario_id)
  OR NOT EXISTS (SELECT 1 FROM venta WHERE id = NEW.venta_id AND estado = 'COMPLETADA')
BEGIN SELECT RAISE(ABORT, 'Turno no abierto del usuario o venta no devolvible'); END;

CREATE TRIGGER tg_dev_detalle_valido BEFORE INSERT ON devolucion_detalle
WHEN NOT EXISTS (SELECT 1 FROM devolucion dv JOIN venta_detalle d ON d.venta_id = dv.venta_id
                 WHERE dv.id = NEW.devolucion_id AND d.id = NEW.venta_detalle_id
                   AND NEW.cantidad_base = NEW.cantidad * d.factor)
  OR coalesce((SELECT sum(cantidad) FROM devolucion_detalle WHERE venta_detalle_id = NEW.venta_detalle_id), 0)
     + NEW.cantidad > (SELECT cantidad FROM venta_detalle WHERE id = NEW.venta_detalle_id)
BEGIN SELECT RAISE(ABORT, 'Devolución mayor que lo vendido o línea de otra venta'); END;

CREATE TRIGGER tg_dev_lote_valido BEFORE INSERT ON devolucion_detalle_lote
WHEN NOT EXISTS (
       SELECT 1 FROM devolucion_detalle dd
       JOIN venta_detalle_lote vl ON vl.id = NEW.venta_detalle_lote_id AND vl.venta_detalle_id = dd.venta_detalle_id
       JOIN movimiento_stock m ON m.id = NEW.movimiento_stock_id
       JOIN ubicacion u ON u.id = NEW.ubicacion_id
       WHERE dd.id = NEW.devolucion_detalle_id
         AND m.tipo = 'DEVOLUCION_CLIENTE' AND m.lote_id = vl.lote_id AND m.ubicacion_id = NEW.ubicacion_id
         AND m.cantidad = NEW.cantidad_base
         AND m.referencia_tipo = 'DEVOLUCION_DETALLE' AND m.referencia_id = NEW.devolucion_detalle_id
         AND u.permite_venta = 0)
  OR coalesce((SELECT sum(cantidad_base) FROM devolucion_detalle_lote WHERE venta_detalle_lote_id = NEW.venta_detalle_lote_id), 0)
     + NEW.cantidad_base > (SELECT cantidad_base FROM venta_detalle_lote WHERE id = NEW.venta_detalle_lote_id)
BEGIN SELECT RAISE(ABORT, 'La devolución de lote no coincide con la venta, el stock o la ubicación (sin venta)'); END;

CREATE TRIGGER tg_dev_sin_update BEFORE UPDATE ON devolucion
BEGIN SELECT RAISE(ABORT, 'Las devoluciones no se editan'); END;
CREATE TRIGGER tg_dev_sin_delete BEFORE DELETE ON devolucion
BEGIN SELECT RAISE(ABORT, 'Las devoluciones no se eliminan'); END;
CREATE TRIGGER tg_devdet_sin_update BEFORE UPDATE ON devolucion_detalle
BEGIN SELECT RAISE(ABORT, 'Las devoluciones no se editan'); END;
CREATE TRIGGER tg_devdet_sin_delete BEFORE DELETE ON devolucion_detalle
BEGIN SELECT RAISE(ABORT, 'Las devoluciones no se eliminan'); END;
CREATE TRIGGER tg_devlote_sin_update BEFORE UPDATE ON devolucion_detalle_lote
BEGIN SELECT RAISE(ABORT, 'Las devoluciones no se editan'); END;
CREATE TRIGGER tg_devlote_sin_delete BEFORE DELETE ON devolucion_detalle_lote
BEGIN SELECT RAISE(ABORT, 'Las devoluciones no se eliminan'); END;
