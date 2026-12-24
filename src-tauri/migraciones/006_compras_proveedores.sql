-- Borrador de diseño: compras y recepción por lotes, costos, autorización de ingreso de controlados,
-- pagos a proveedores y devoluciones al proveedor (SQLite >= 3.37).
-- Se aplica después de 001..005. Cada conexión debe activar:
--   PRAGMA foreign_keys = ON;
--   PRAGMA recursive_triggers = ON;
-- Dinero: enteros en centavos de Bs. Cantidades: enteros (unidad base o presentación, según la columna).
-- Costos: el total de cada línea se guarda entero; el costo unitario se deriva y nunca se redondea antes de sumar.

---------------------------------------------------------------- Configuración

-- Una sola fila. Los valores son iniciales y los confirma el regente o el administrador.
CREATE TABLE config_compra (
  id                      INTEGER PRIMARY KEY CHECK (id = 1),
  vida_util_minima_dias   INTEGER NOT NULL DEFAULT 0 CHECK (vida_util_minima_dias >= 0),  -- 0 = sin mínimo (solo se rechaza lo vencido)
  tolerancia_costo_pb     INTEGER NOT NULL DEFAULT 2000 CHECK (tolerancia_costo_pb > 0),  -- 20 % de variación frente al costo anterior
  frio_min_dc             INTEGER NOT NULL DEFAULT 20,   -- décimas de °C: 2,0
  frio_max_dc             INTEGER NOT NULL DEFAULT 80,   -- 8,0
  modificado_por          INTEGER REFERENCES usuario(id),
  modificado_en           TEXT,
  CHECK (frio_min_dc < frio_max_dc)
) STRICT;

INSERT INTO config_compra (id) VALUES (1);

CREATE TRIGGER tg_config_compra_usuario BEFORE UPDATE ON config_compra
WHEN NEW.modificado_por IS NULL OR NEW.modificado_en IS NULL
BEGIN SELECT RAISE(ABORT, 'Todo cambio de la configuración de compras indica quién lo hizo y cuándo'); END;

CREATE TRIGGER tg_config_compra_sin_delete BEFORE DELETE ON config_compra
BEGIN SELECT RAISE(ABORT, 'La configuración de compras no se elimina'); END;

---------------------------------------------------------------- Autorización de ingreso de controlados

-- Documento que respalda la compra de psicotrópicos o estupefacientes. Quién lo emite y qué exige la norma
-- no está verificado: aquí solo se guarda su rastro y se limita lo que se puede recibir con él.
CREATE TABLE autorizacion_ingreso (
  id              INTEGER PRIMARY KEY,
  emisor          TEXT NOT NULL CHECK (length(trim(emisor)) > 0),    -- por ejemplo SEDES, AGEMED o el propio regente
  numero          TEXT NOT NULL CHECK (length(trim(numero)) > 0),
  fecha_emision   TEXT NOT NULL CHECK (fecha_emision IS date(fecha_emision)),
  vigente_hasta   TEXT CHECK (vigente_hasta IS NULL OR vigente_hasta IS date(vigente_hasta)),
  proveedor_id    INTEGER REFERENCES proveedor(id),                  -- NULL = sirve para cualquier proveedor
  estado          TEXT NOT NULL DEFAULT 'VIGENTE' CHECK (estado IN ('VIGENTE','ANULADA')),
  registrado_por  INTEGER NOT NULL REFERENCES usuario(id),           -- debe ser regente
  registrado_en   TEXT NOT NULL DEFAULT (datetime('now')),
  observacion     TEXT,
  UNIQUE (emisor, numero),
  CHECK (vigente_hasta IS NULL OR vigente_hasta >= fecha_emision)
) STRICT;

CREATE TRIGGER tg_autorizacion_regente BEFORE INSERT ON autorizacion_ingreso
WHEN coalesce((SELECT rol FROM usuario WHERE id = NEW.registrado_por), '') <> 'REGENTE'
BEGIN SELECT RAISE(ABORT, 'Solo un regente farmacéutico registra la autorización de ingreso de controlados'); END;

CREATE TABLE autorizacion_ingreso_item (
  id               INTEGER PRIMARY KEY,
  autorizacion_id  INTEGER NOT NULL REFERENCES autorizacion_ingreso(id),
  producto_id      INTEGER NOT NULL REFERENCES producto(id),
  cantidad_base    INTEGER NOT NULL CHECK (cantidad_base > 0),
  UNIQUE (autorizacion_id, producto_id)
) STRICT;

CREATE TRIGGER tg_autorizacion_item_controlado BEFORE INSERT ON autorizacion_ingreso_item
WHEN (SELECT c.libro FROM producto p JOIN categoria_control c ON c.id = p.categoria_control_id
      WHERE p.id = NEW.producto_id) IS NULL
BEGIN SELECT RAISE(ABORT, 'La autorización de ingreso es solo para productos con libro de control'); END;

CREATE TRIGGER tg_autorizacion_item_anulada BEFORE INSERT ON autorizacion_ingreso_item
WHEN (SELECT estado FROM autorizacion_ingreso WHERE id = NEW.autorizacion_id) <> 'VIGENTE'
BEGIN SELECT RAISE(ABORT, 'La autorización está anulada'); END;

CREATE TRIGGER tg_autorizacion_item_sin_delete BEFORE DELETE ON autorizacion_ingreso_item
BEGIN SELECT RAISE(ABORT, 'Los renglones de una autorización no se eliminan'); END;

CREATE TRIGGER tg_autorizacion_item_inmutable BEFORE UPDATE OF autorizacion_id, producto_id ON autorizacion_ingreso_item
BEGIN SELECT RAISE(ABORT, 'El renglón de la autorización no cambia de autorización ni de producto'); END;

-- Anulada es un estado final y solo se alcanza si la autorización no respaldó ninguna compra.
CREATE TRIGGER tg_autorizacion_estado BEFORE UPDATE ON autorizacion_ingreso
WHEN OLD.estado = 'ANULADA'
  OR NEW.id <> OLD.id OR NEW.emisor <> OLD.emisor OR NEW.numero <> OLD.numero
  OR NEW.fecha_emision <> OLD.fecha_emision OR NEW.registrado_por <> OLD.registrado_por
BEGIN SELECT RAISE(ABORT, 'La autorización no se modifica; solo se anula'); END;

CREATE TRIGGER tg_autorizacion_anular_usada BEFORE UPDATE OF estado ON autorizacion_ingreso
WHEN NEW.estado = 'ANULADA'
 AND EXISTS (SELECT 1 FROM compra_detalle d JOIN autorizacion_ingreso_item i ON i.id = d.autorizacion_item_id
             WHERE i.autorizacion_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'La autorización ya respalda una compra: no se anula'); END;

CREATE TABLE compra (
  id                        INTEGER PRIMARY KEY,
  proveedor_id              INTEGER NOT NULL REFERENCES proveedor(id),
  doc_tipo                  TEXT NOT NULL CHECK (doc_tipo IN ('FACTURA','NOTA_ENTREGA','OTRO')),
  doc_numero                TEXT NOT NULL CHECK (length(trim(doc_numero)) > 0),
  doc_autorizacion          TEXT,    -- CUF o número de autorización de la factura de compra
  doc_fecha                 TEXT NOT NULL CHECK (doc_fecha IS date(doc_fecha)),
  total_documento_centavos  INTEGER NOT NULL CHECK (total_documento_centavos >= 0),
  condicion                 TEXT NOT NULL CHECK (condicion IN ('CONTADO','CREDITO')),
  pagar_hasta               TEXT CHECK (pagar_hasta IS NULL OR pagar_hasta IS date(pagar_hasta)),
  estado                    TEXT NOT NULL DEFAULT 'BORRADOR' CHECK (estado IN ('BORRADOR','CONFIRMADA','CANCELADA')),
  creado_por                INTEGER NOT NULL REFERENCES usuario(id),
  creado_en                 TEXT NOT NULL DEFAULT (datetime('now')),
  confirmado_por            INTEGER REFERENCES usuario(id),
  confirmado_en             TEXT,    -- UTC; la fecha de recepción es date(confirmado_en, '-4 hours')
  observacion               TEXT,
  CHECK ((estado = 'CONFIRMADA' AND confirmado_por IS NOT NULL AND confirmado_en IS NOT NULL)
      OR (estado <> 'CONFIRMADA' AND confirmado_por IS NULL AND confirmado_en IS NULL)),
  CHECK (doc_tipo <> 'FACTURA' OR length(trim(coalesce(doc_autorizacion,''))) > 0),
  CHECK (condicion <> 'CREDITO' OR pagar_hasta IS NOT NULL)
) STRICT;

-- Un mismo documento no se registra dos veces para el mismo proveedor (salvo compras canceladas).
CREATE UNIQUE INDEX ux_compra_documento ON compra (proveedor_id, doc_tipo, doc_numero) WHERE estado <> 'CANCELADA';
CREATE INDEX ix_compra_estado ON compra (estado, doc_fecha);

-- Una compra confirmada o cancelada no se toca; la cancelación solo es posible sin movimientos.
CREATE TRIGGER tg_compra_final BEFORE UPDATE ON compra
WHEN OLD.estado <> 'BORRADOR'
BEGIN SELECT RAISE(ABORT, 'Una compra confirmada o cancelada no se modifica; se corrige con una devolución al proveedor'); END;

CREATE TRIGGER tg_compra_cancelar BEFORE UPDATE OF estado ON compra
WHEN NEW.estado = 'CANCELADA'
 AND EXISTS (SELECT 1 FROM compra_detalle_lote cdl JOIN compra_detalle d ON d.id = cdl.compra_detalle_id
             WHERE d.compra_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'La compra ya recibió mercadería: no se cancela'); END;

CREATE TRIGGER tg_compra_sin_delete BEFORE DELETE ON compra
BEGIN SELECT RAISE(ABORT, 'Las compras no se eliminan; se cancelan'); END;

CREATE TABLE compra_detalle (
  id                         INTEGER PRIMARY KEY,
  compra_id                  INTEGER NOT NULL REFERENCES compra(id),
  linea                      INTEGER NOT NULL CHECK (linea > 0),
  producto_id                INTEGER NOT NULL REFERENCES producto(id),
  presentacion_id            INTEGER NOT NULL REFERENCES presentacion(id),
  factor                     INTEGER NOT NULL CHECK (factor >= 1),   -- copia del factor al comprar
  cantidad_presentacion      INTEGER NOT NULL CHECK (cantidad_presentacion >= 1),
  bonificacion_presentacion  INTEGER NOT NULL DEFAULT 0 CHECK (bonificacion_presentacion >= 0),  -- unidades regaladas
  cantidad_base              INTEGER NOT NULL CHECK (cantidad_base >= 1),   -- (compradas + bonificadas) x factor
  costo_bruto_centavos       INTEGER NOT NULL CHECK (costo_bruto_centavos >= 0),
  descuento_centavos         INTEGER NOT NULL DEFAULT 0 CHECK (descuento_centavos >= 0),
  costo_neto_centavos        INTEGER NOT NULL CHECK (costo_neto_centavos >= 0),   -- costo total de la línea, bonificación incluida
  autorizacion_item_id       INTEGER REFERENCES autorizacion_ingreso_item(id),
  temperatura_dc             INTEGER,   -- décimas de °C medidas al recibir (cadena de frío)
  costo_ref_centavos         INTEGER,   -- costo por presentación de la compra anterior, copiado al crear la línea
  excepcion_usuario_id       INTEGER REFERENCES usuario(id),
  excepcion_motivo           TEXT,
  UNIQUE (compra_id, linea),
  CHECK (descuento_centavos <= costo_bruto_centavos),
  CHECK (costo_neto_centavos = costo_bruto_centavos - descuento_centavos),
  CHECK (cantidad_base = (cantidad_presentacion + bonificacion_presentacion) * factor),
  CHECK ((excepcion_usuario_id IS NULL AND excepcion_motivo IS NULL)
      OR (excepcion_usuario_id IS NOT NULL AND length(trim(coalesce(excepcion_motivo,''))) > 0))
) STRICT;

CREATE INDEX ix_compra_detalle_producto ON compra_detalle (producto_id);

CREATE TRIGGER tg_cd_validar BEFORE INSERT ON compra_detalle
WHEN (SELECT estado FROM compra WHERE id = NEW.compra_id) <> 'BORRADOR'
  OR NOT EXISTS (SELECT 1 FROM presentacion WHERE id = NEW.presentacion_id
                 AND producto_id = NEW.producto_id AND factor = NEW.factor)
  OR (NEW.autorizacion_item_id IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM autorizacion_ingreso_item i JOIN autorizacion_ingreso a ON a.id = i.autorizacion_id
                      WHERE i.id = NEW.autorizacion_item_id AND i.producto_id = NEW.producto_id
                        AND a.estado = 'VIGENTE'))
BEGIN SELECT RAISE(ABORT, 'Línea de compra inválida: compra no editable, presentación o factor ajenos al producto, o autorización anulada o de otro producto'); END;

-- Copia el último costo conocido por presentación para detectar saltos de precio al confirmar.
CREATE TRIGGER tg_cd_costo_ref AFTER INSERT ON compra_detalle
WHEN NEW.costo_ref_centavos IS NULL
BEGIN
  UPDATE compra_detalle SET costo_ref_centavos =
    (SELECT pp.ultimo_costo_centavos FROM producto_proveedor pp
     JOIN compra c ON c.id = NEW.compra_id
     WHERE pp.producto_id = NEW.producto_id AND pp.proveedor_id = c.proveedor_id
       AND pp.presentacion_id = NEW.presentacion_id)
  WHERE id = NEW.id;
END;

CREATE TRIGGER tg_cd_editable_update BEFORE UPDATE ON compra_detalle
WHEN (SELECT estado FROM compra WHERE id = OLD.compra_id) <> 'BORRADOR'
  OR NEW.compra_id <> OLD.compra_id OR NEW.producto_id <> OLD.producto_id
BEGIN SELECT RAISE(ABORT, 'La línea de una compra confirmada no se modifica'); END;

CREATE TRIGGER tg_cd_editable_delete BEFORE DELETE ON compra_detalle
WHEN (SELECT estado FROM compra WHERE id = OLD.compra_id) <> 'BORRADOR'
  OR EXISTS (SELECT 1 FROM compra_detalle_lote WHERE compra_detalle_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'La línea de una compra confirmada no se elimina'); END;

-- Lotes recibidos por línea. Se crean en la misma transacción que confirma la compra.
CREATE TABLE compra_detalle_lote (
  id                   INTEGER PRIMARY KEY,
  compra_detalle_id    INTEGER NOT NULL REFERENCES compra_detalle(id),
  lote_id              INTEGER NOT NULL REFERENCES lote(id),
  ubicacion_id         INTEGER NOT NULL REFERENCES ubicacion(id),
  cantidad_base        INTEGER NOT NULL CHECK (cantidad_base >= 1),
  costo_centavos       INTEGER NOT NULL CHECK (costo_centavos >= 0),   -- parte del costo neto de la línea
  movimiento_stock_id  INTEGER NOT NULL UNIQUE REFERENCES movimiento_stock(id),
  UNIQUE (compra_detalle_id, lote_id, ubicacion_id)
) STRICT;

-- El movimiento de stock es el que cambia el saldo; esta fila solo lo une con la línea y el costo.
CREATE TRIGGER tg_cdl_validar BEFORE INSERT ON compra_detalle_lote
WHEN NOT EXISTS (
       SELECT 1 FROM compra_detalle d
       JOIN compra c ON c.id = d.compra_id AND c.estado = 'BORRADOR'
       JOIN lote l ON l.id = NEW.lote_id AND l.producto_id = d.producto_id
       JOIN movimiento_stock m ON m.id = NEW.movimiento_stock_id
       WHERE d.id = NEW.compra_detalle_id
         AND m.tipo = 'COMPRA' AND m.lote_id = NEW.lote_id AND m.ubicacion_id = NEW.ubicacion_id
         AND m.cantidad = NEW.cantidad_base AND m.costo_total_centavos = NEW.costo_centavos
         AND m.referencia_tipo = 'COMPRA_DETALLE' AND m.referencia_id = NEW.compra_detalle_id)
BEGIN SELECT RAISE(ABORT, 'El lote recibido no coincide con la línea de compra, el producto o su movimiento de stock'); END;

CREATE TRIGGER tg_cdl_no_vencido BEFORE INSERT ON compra_detalle_lote
WHEN (SELECT l.fecha_vencimiento FROM lote l WHERE l.id = NEW.lote_id)
     < date((SELECT fecha_hora FROM movimiento_stock WHERE id = NEW.movimiento_stock_id), '-4 hours')
BEGIN SELECT RAISE(ABORT, 'No se recibe un lote vencido'); END;

CREATE TRIGGER tg_cdl_sin_update BEFORE UPDATE ON compra_detalle_lote
BEGIN SELECT RAISE(ABORT, 'La recepción por lote no se edita'); END;
CREATE TRIGGER tg_cdl_sin_delete BEFORE DELETE ON compra_detalle_lote
BEGIN SELECT RAISE(ABORT, 'La recepción por lote no se elimina'); END;

-- Al confirmar la compra se actualiza el último costo del producto con ese proveedor
-- (costo neto de la línea entre unidades recibidas, redondeo half-up, mínimo 1 centavo).
-- Una compra con fecha anterior a la del último costo registrado no lo reemplaza.
CREATE TRIGGER tg_compra_confirmada_costo AFTER UPDATE OF estado ON compra
WHEN NEW.estado = 'CONFIRMADA' AND OLD.estado = 'BORRADOR'
BEGIN
  INSERT INTO producto_proveedor (producto_id, proveedor_id, presentacion_id, ultimo_costo_centavos, ultimo_costo_fecha)
  SELECT d.producto_id, NEW.proveedor_id, d.presentacion_id,
         max(1, (2 * d.costo_neto_centavos + (d.cantidad_presentacion + d.bonificacion_presentacion))
                / (2 * (d.cantidad_presentacion + d.bonificacion_presentacion))),
         NEW.doc_fecha
  FROM compra_detalle d
  WHERE d.compra_id = NEW.id AND d.costo_neto_centavos > 0
  ORDER BY d.linea
  ON CONFLICT (producto_id, proveedor_id) DO UPDATE SET
    presentacion_id       = excluded.presentacion_id,
    ultimo_costo_centavos = excluded.ultimo_costo_centavos,
    ultimo_costo_fecha    = excluded.ultimo_costo_fecha
  WHERE producto_proveedor.ultimo_costo_fecha IS NULL
     OR excluded.ultimo_costo_fecha >= producto_proveedor.ultimo_costo_fecha;
END;

---------------------------------------------------------------- Pagos al proveedor

CREATE TABLE pago_proveedor (
  id                   INTEGER PRIMARY KEY,
  compra_id            INTEGER NOT NULL REFERENCES compra(id),
  monto_centavos       INTEGER NOT NULL CHECK (monto_centavos > 0),
  medio_pago_id        INTEGER NOT NULL REFERENCES medio_pago(id),
  referencia           TEXT,   -- nº de transferencia, cheque, etc.
  movimiento_caja_id   INTEGER UNIQUE REFERENCES movimiento_caja(id),   -- obligatorio si sale efectivo de la caja
  usuario_id           INTEGER NOT NULL REFERENCES usuario(id),
  fecha_hora           TEXT NOT NULL DEFAULT (datetime('now')),
  observacion          TEXT
) STRICT;

CREATE INDEX ix_pago_proveedor_compra ON pago_proveedor (compra_id);

CREATE TRIGGER tg_pago_prov_compra BEFORE INSERT ON pago_proveedor
WHEN (SELECT estado FROM compra WHERE id = NEW.compra_id) <> 'CONFIRMADA'
BEGIN SELECT RAISE(ABORT, 'Solo se paga una compra confirmada'); END;

-- Efectivo sale de la caja y la deja registrada (RETIRO o GASTO por el mismo monto); otros medios no tocan la caja.
CREATE TRIGGER tg_pago_prov_medio BEFORE INSERT ON pago_proveedor
WHEN (SELECT es_efectivo FROM medio_pago WHERE id = NEW.medio_pago_id) = 1
      AND NOT EXISTS (SELECT 1 FROM movimiento_caja WHERE id = NEW.movimiento_caja_id
                      AND tipo IN ('RETIRO','GASTO') AND monto_centavos = NEW.monto_centavos)
  OR (SELECT es_efectivo FROM medio_pago WHERE id = NEW.medio_pago_id) = 0 AND NEW.movimiento_caja_id IS NOT NULL
  OR (SELECT requiere_referencia FROM medio_pago WHERE id = NEW.medio_pago_id) = 1
      AND length(trim(coalesce(NEW.referencia,''))) = 0
BEGIN SELECT RAISE(ABORT, 'Pago inválido: el efectivo exige su retiro de caja por el mismo monto y los demás medios su referencia'); END;

CREATE TRIGGER tg_pago_prov_saldo BEFORE INSERT ON pago_proveedor
WHEN NEW.monto_centavos > (SELECT saldo_centavos FROM v_compra_saldo WHERE compra_id = NEW.compra_id)
BEGIN SELECT RAISE(ABORT, 'El pago supera el saldo de la compra'); END;

CREATE TRIGGER tg_pago_prov_sin_update BEFORE UPDATE ON pago_proveedor
BEGIN SELECT RAISE(ABORT, 'Los pagos no se editan; se corrigen con un asiento aparte'); END;
CREATE TRIGGER tg_pago_prov_sin_delete BEFORE DELETE ON pago_proveedor
BEGIN SELECT RAISE(ABORT, 'Los pagos no se eliminan'); END;

---------------------------------------------------------------- Devoluciones al proveedor

CREATE TABLE devolucion_proveedor (
  id                INTEGER PRIMARY KEY,
  proveedor_id      INTEGER NOT NULL REFERENCES proveedor(id),
  compra_id         INTEGER REFERENCES compra(id),    -- si se conoce, el crédito reduce el saldo de esa compra
  motivo            TEXT NOT NULL CHECK (motivo IN ('VENCIDO','DANADO','ERROR_ENTREGA','RETIRO_SANITARIO','OTRO')),
  documento         TEXT NOT NULL CHECK (length(trim(documento)) > 0),   -- nota de crédito, acta o guía
  credito_centavos  INTEGER NOT NULL DEFAULT 0 CHECK (credito_centavos >= 0),
  estado            TEXT NOT NULL DEFAULT 'BORRADOR' CHECK (estado IN ('BORRADOR','CONFIRMADA','CANCELADA')),
  usuario_id        INTEGER NOT NULL REFERENCES usuario(id),
  creado_en         TEXT NOT NULL DEFAULT (datetime('now')),
  confirmado_en     TEXT,
  observacion       TEXT,
  CHECK ((estado = 'CONFIRMADA') = (confirmado_en IS NOT NULL)),
  CHECK (credito_centavos = 0 OR compra_id IS NOT NULL)
) STRICT;

CREATE TRIGGER tg_devprov_proveedor BEFORE INSERT ON devolucion_proveedor
WHEN NEW.compra_id IS NOT NULL
 AND (SELECT proveedor_id FROM compra WHERE id = NEW.compra_id) <> NEW.proveedor_id
BEGIN SELECT RAISE(ABORT, 'La compra pertenece a otro proveedor'); END;

CREATE TRIGGER tg_devprov_final BEFORE UPDATE ON devolucion_proveedor
WHEN OLD.estado <> 'BORRADOR'
BEGIN SELECT RAISE(ABORT, 'Una devolución confirmada o cancelada no se modifica'); END;

CREATE TRIGGER tg_devprov_cancelar BEFORE UPDATE OF estado ON devolucion_proveedor
WHEN NEW.estado = 'CANCELADA'
 AND EXISTS (SELECT 1 FROM devolucion_proveedor_lote WHERE devolucion_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'La devolución ya movió stock: no se cancela'); END;

CREATE TRIGGER tg_devprov_sin_delete BEFORE DELETE ON devolucion_proveedor
BEGIN SELECT RAISE(ABORT, 'Las devoluciones no se eliminan; se cancelan'); END;

CREATE TABLE devolucion_proveedor_lote (
  id                   INTEGER PRIMARY KEY,
  devolucion_id        INTEGER NOT NULL REFERENCES devolucion_proveedor(id),
  lote_id              INTEGER NOT NULL REFERENCES lote(id),
  ubicacion_id         INTEGER NOT NULL REFERENCES ubicacion(id),
  cantidad_base        INTEGER NOT NULL CHECK (cantidad_base >= 1),
  movimiento_stock_id  INTEGER NOT NULL UNIQUE REFERENCES movimiento_stock(id),
  UNIQUE (devolucion_id, lote_id, ubicacion_id)
) STRICT;

-- El lote debe haberse recibido de ese proveedor, y no se devuelve más de lo recibido en la compra indicada.
CREATE TRIGGER tg_dpl_validar BEFORE INSERT ON devolucion_proveedor_lote
WHEN NOT EXISTS (
       SELECT 1 FROM devolucion_proveedor dp
       JOIN movimiento_stock m ON m.id = NEW.movimiento_stock_id
       WHERE dp.id = NEW.devolucion_id AND dp.estado = 'BORRADOR'
         AND m.tipo = 'DEVOLUCION_PROVEEDOR' AND m.lote_id = NEW.lote_id AND m.ubicacion_id = NEW.ubicacion_id
         AND m.cantidad = -NEW.cantidad_base
         AND m.referencia_tipo = 'DEVOLUCION_PROVEEDOR' AND m.referencia_id = NEW.devolucion_id
         AND EXISTS (SELECT 1 FROM compra_detalle_lote cdl
                     JOIN compra_detalle d ON d.id = cdl.compra_detalle_id
                     JOIN compra c ON c.id = d.compra_id
                     WHERE cdl.lote_id = NEW.lote_id AND c.proveedor_id = dp.proveedor_id
                       AND c.estado = 'CONFIRMADA' AND (dp.compra_id IS NULL OR c.id = dp.compra_id)))
BEGIN SELECT RAISE(ABORT, 'La devolución no coincide con su movimiento, o el lote no se recibió de ese proveedor o compra'); END;

CREATE TRIGGER tg_dpl_no_excede BEFORE INSERT ON devolucion_proveedor_lote
WHEN (SELECT compra_id FROM devolucion_proveedor WHERE id = NEW.devolucion_id) IS NOT NULL
 AND NEW.cantidad_base + coalesce((SELECT sum(x.cantidad_base) FROM devolucion_proveedor_lote x
                                   JOIN devolucion_proveedor y ON y.id = x.devolucion_id
                                   WHERE x.lote_id = NEW.lote_id AND y.compra_id =
                                         (SELECT compra_id FROM devolucion_proveedor WHERE id = NEW.devolucion_id)
                                     AND y.estado <> 'CANCELADA'), 0)
     > (SELECT sum(cdl.cantidad_base) FROM compra_detalle_lote cdl
        JOIN compra_detalle d ON d.id = cdl.compra_detalle_id
        WHERE cdl.lote_id = NEW.lote_id
          AND d.compra_id = (SELECT compra_id FROM devolucion_proveedor WHERE id = NEW.devolucion_id))
BEGIN SELECT RAISE(ABORT, 'Se devuelve más de lo recibido de ese lote en la compra'); END;

CREATE TRIGGER tg_dpl_sin_update BEFORE UPDATE ON devolucion_proveedor_lote
BEGIN SELECT RAISE(ABORT, 'La devolución por lote no se edita'); END;
CREATE TRIGGER tg_dpl_sin_delete BEFORE DELETE ON devolucion_proveedor_lote
BEGIN SELECT RAISE(ABORT, 'La devolución por lote no se elimina'); END;

---------------------------------------------------------------- Vistas

-- Saldo por compra: total menos pagos y créditos de devoluciones confirmadas ligadas a la compra.
CREATE VIEW v_compra_saldo AS
SELECT c.id AS compra_id, c.proveedor_id, c.condicion, c.pagar_hasta,
       c.total_documento_centavos AS total_centavos,
       coalesce((SELECT sum(monto_centavos) FROM pago_proveedor WHERE compra_id = c.id), 0) AS pagado_centavos,
       coalesce((SELECT sum(credito_centavos) FROM devolucion_proveedor
                 WHERE compra_id = c.id AND estado = 'CONFIRMADA'), 0) AS credito_centavos,
       c.total_documento_centavos
         - coalesce((SELECT sum(monto_centavos) FROM pago_proveedor WHERE compra_id = c.id), 0)
         - coalesce((SELECT sum(credito_centavos) FROM devolucion_proveedor
                     WHERE compra_id = c.id AND estado = 'CONFIRMADA'), 0) AS saldo_centavos,
       CASE
         WHEN c.estado <> 'CONFIRMADA' THEN NULL
         WHEN c.total_documento_centavos
                - coalesce((SELECT sum(monto_centavos) FROM pago_proveedor WHERE compra_id = c.id), 0)
                - coalesce((SELECT sum(credito_centavos) FROM devolucion_proveedor
                            WHERE compra_id = c.id AND estado = 'CONFIRMADA'), 0) <= 0 THEN 'PAGADA'
         WHEN c.condicion = 'CONTADO' THEN 'CONTADO_SIN_PAGAR'
         WHEN c.pagar_hasta < date('now','-4 hours') THEN 'VENCIDA'
         ELSE 'POR_PAGAR'
       END AS situacion
FROM compra c;

-- Cuánto autorizó cada renglón y cuánto se recibió con él (compras confirmadas, bonificación incluida).
CREATE VIEW v_autorizacion_saldo AS
SELECT i.id AS autorizacion_item_id, a.id AS autorizacion_id, a.emisor, a.numero, i.producto_id,
       i.cantidad_base AS autorizada_base,
       coalesce((SELECT sum(d.cantidad_base) FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
                 WHERE d.autorizacion_item_id = i.id AND c.estado = 'CONFIRMADA'), 0) AS recibida_base,
       i.cantidad_base
         - coalesce((SELECT sum(d.cantidad_base) FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
                     WHERE d.autorizacion_item_id = i.id AND c.estado = 'CONFIRMADA'), 0) AS saldo_base,
       a.vigente_hasta, a.estado
FROM autorizacion_ingreso_item i JOIN autorizacion_ingreso a ON a.id = i.autorizacion_id;

-- Controles de una compra confirmada. La aplicación confirma solo si no devuelve filas para ella.
CREATE VIEW v_compra_descuadre AS
SELECT c.id AS compra_id, 'SIN_LINEAS' AS problema, NULL AS detalle_id
FROM compra c WHERE c.estado = 'CONFIRMADA' AND NOT EXISTS (SELECT 1 FROM compra_detalle WHERE compra_id = c.id)
UNION ALL
SELECT c.id, 'TOTAL_DOCUMENTO_NO_COINCIDE', NULL
FROM compra c WHERE c.estado = 'CONFIRMADA'
  AND c.total_documento_centavos <> coalesce((SELECT sum(costo_neto_centavos) FROM compra_detalle WHERE compra_id = c.id), 0)
UNION ALL
SELECT c.id, 'FECHA_DOCUMENTO_FUTURA', NULL
FROM compra c WHERE c.estado = 'CONFIRMADA' AND c.doc_fecha > date(c.confirmado_en, '-4 hours')
UNION ALL
SELECT d.compra_id, 'LOTES_NO_COINCIDEN_CON_LA_CANTIDAD', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
WHERE c.estado = 'CONFIRMADA'
  AND d.cantidad_base <> coalesce((SELECT sum(cantidad_base) FROM compra_detalle_lote WHERE compra_detalle_id = d.id), 0)
UNION ALL
SELECT d.compra_id, 'COSTO_DE_LOTES_NO_COINCIDE', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
WHERE c.estado = 'CONFIRMADA'
  AND d.costo_neto_centavos <> coalesce((SELECT sum(costo_centavos) FROM compra_detalle_lote WHERE compra_detalle_id = d.id), 0)
UNION ALL
-- controlados: asiento de ingreso por cada lote recibido
SELECT d.compra_id, 'LIBRO_FALTANTE', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
JOIN producto p ON p.id = d.producto_id JOIN categoria_control cc ON cc.id = p.categoria_control_id
JOIN compra_detalle_lote cdl ON cdl.compra_detalle_id = d.id
WHERE c.estado = 'CONFIRMADA' AND cc.libro IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM asiento_libro a WHERE a.movimiento_stock_id = cdl.movimiento_stock_id AND a.tipo = 'INGRESO')
UNION ALL
SELECT d.compra_id, 'AUTORIZACION_FALTANTE', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
JOIN producto p ON p.id = d.producto_id JOIN categoria_control cc ON cc.id = p.categoria_control_id
WHERE c.estado = 'CONFIRMADA' AND cc.libro IS NOT NULL AND d.autorizacion_item_id IS NULL
UNION ALL
SELECT d.compra_id, 'AUTORIZACION_VENCIDA', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
JOIN autorizacion_ingreso_item i ON i.id = d.autorizacion_item_id
JOIN autorizacion_ingreso a ON a.id = i.autorizacion_id
WHERE c.estado = 'CONFIRMADA' AND a.vigente_hasta IS NOT NULL AND a.vigente_hasta < date(c.confirmado_en, '-4 hours')
UNION ALL
SELECT d.compra_id, 'AUTORIZACION_DE_OTRO_PROVEEDOR', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
JOIN autorizacion_ingreso_item i ON i.id = d.autorizacion_item_id
JOIN autorizacion_ingreso a ON a.id = i.autorizacion_id
WHERE c.estado = 'CONFIRMADA' AND a.proveedor_id IS NOT NULL AND a.proveedor_id <> c.proveedor_id
UNION ALL
SELECT d.compra_id, 'AUTORIZACION_EXCEDIDA', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
JOIN v_autorizacion_saldo s ON s.autorizacion_item_id = d.autorizacion_item_id
WHERE c.estado = 'CONFIRMADA' AND s.saldo_base < 0
UNION ALL
-- cadena de frío: temperatura registrada y, si está fuera de rango, mercadería fuera de ubicación general
SELECT d.compra_id, 'TEMPERATURA_FALTANTE', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id JOIN producto p ON p.id = d.producto_id
WHERE c.estado = 'CONFIRMADA' AND p.cadena_frio = 1 AND d.temperatura_dc IS NULL
UNION ALL
SELECT DISTINCT d.compra_id, 'FRIO_FUERA_DE_RANGO_EN_UBICACION_GENERAL', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id JOIN producto p ON p.id = d.producto_id
JOIN compra_detalle_lote cdl ON cdl.compra_detalle_id = d.id
JOIN ubicacion u ON u.id = cdl.ubicacion_id
CROSS JOIN config_compra cf
WHERE c.estado = 'CONFIRMADA' AND p.cadena_frio = 1 AND d.temperatura_dc IS NOT NULL
  AND (d.temperatura_dc < cf.frio_min_dc OR d.temperatura_dc > cf.frio_max_dc)
  AND u.tipo = 'GENERAL'
UNION ALL
-- vida útil mínima, salvo excepción autorizada
SELECT DISTINCT d.compra_id, 'VIDA_UTIL_INSUFICIENTE', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
JOIN compra_detalle_lote cdl ON cdl.compra_detalle_id = d.id JOIN lote l ON l.id = cdl.lote_id
CROSS JOIN config_compra cf
WHERE c.estado = 'CONFIRMADA' AND cf.vida_util_minima_dias > 0 AND d.excepcion_usuario_id IS NULL
  AND l.fecha_vencimiento IS NOT NULL
  AND l.fecha_vencimiento < date(date(c.confirmado_en, '-4 hours'), '+' || cf.vida_util_minima_dias || ' days')
UNION ALL
-- salto de costo frente a la compra anterior (misma presentación), salvo excepción autorizada.
-- |neto - ref x cantidad| / (ref x cantidad) > tolerancia, sin dividir
SELECT d.compra_id, 'COSTO_FUERA_DE_TOLERANCIA', d.id
FROM compra_detalle d JOIN compra c ON c.id = d.compra_id
CROSS JOIN config_compra cf
WHERE c.estado = 'CONFIRMADA' AND d.costo_ref_centavos IS NOT NULL AND d.excepcion_usuario_id IS NULL
  AND d.costo_neto_centavos > 0
  AND abs(d.costo_neto_centavos - d.costo_ref_centavos * (d.cantidad_presentacion + d.bonificacion_presentacion)) * 10000
      > cf.tolerancia_costo_pb * d.costo_ref_centavos * (d.cantidad_presentacion + d.bonificacion_presentacion);

-- Controles de una devolución confirmada al proveedor.
CREATE VIEW v_devprov_descuadre AS
SELECT dp.id AS devolucion_id, 'SIN_LOTES' AS problema, NULL AS detalle_id
FROM devolucion_proveedor dp
WHERE dp.estado = 'CONFIRMADA' AND NOT EXISTS (SELECT 1 FROM devolucion_proveedor_lote WHERE devolucion_id = dp.id)
UNION ALL
SELECT dpl.devolucion_id, 'LIBRO_FALTANTE', dpl.id
FROM devolucion_proveedor_lote dpl JOIN devolucion_proveedor dp ON dp.id = dpl.devolucion_id
JOIN lote l ON l.id = dpl.lote_id JOIN producto p ON p.id = l.producto_id
JOIN categoria_control cc ON cc.id = p.categoria_control_id
WHERE dp.estado = 'CONFIRMADA' AND cc.libro IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM asiento_libro a WHERE a.movimiento_stock_id = dpl.movimiento_stock_id
                  AND a.tipo = 'DEVOLUCION_PROVEEDOR')
UNION ALL
SELECT dp.id, 'CREDITO_SUPERA_EL_SALDO', NULL
FROM devolucion_proveedor dp JOIN v_compra_saldo s ON s.compra_id = dp.compra_id
WHERE dp.estado = 'CONFIRMADA' AND s.saldo_centavos < 0;

-- Ingresos de stock por compra que no pasan por una línea de compra (saldo inicial de otra época o error).
CREATE VIEW v_ingreso_sin_compra AS
SELECT m.id AS movimiento_stock_id, m.lote_id, m.cantidad, m.fecha_hora
FROM movimiento_stock m
WHERE m.tipo = 'COMPRA'
  AND NOT EXISTS (SELECT 1 FROM compra_detalle_lote cdl WHERE cdl.movimiento_stock_id = m.id);

-- Costo por lote: costo total de las entradas con costo y unidades que las generaron.
-- El costo unitario es REAL solo para mostrar; los cálculos usan los totales enteros.
CREATE VIEW v_costo_lote AS
SELECT l.id AS lote_id, l.producto_id,
       sum(m.cantidad) AS cantidad_ingresada,
       sum(m.costo_total_centavos) AS costo_total_centavos,
       CAST(sum(m.costo_total_centavos) AS REAL) / sum(m.cantidad) AS costo_unitario_centavos
FROM lote l
JOIN movimiento_stock m ON m.lote_id = l.id AND m.tipo IN ('COMPRA','SALDO_INICIAL') AND m.costo_total_centavos IS NOT NULL
GROUP BY l.id;

-- Costo de lo vendido por tramo de lote: costo del lote x cantidad vendida (aprox. por redondeo; el total
-- del lote es exacto). Lotes sin costo no aparecen: revisar v_lote_sin_costo.
CREATE VIEW v_costo_venta_tramo AS
SELECT vl.id AS venta_detalle_lote_id, vd.venta_id, vd.id AS venta_detalle_id, vl.lote_id, vl.cantidad_base,
       CAST(round(cl.costo_unitario_centavos * vl.cantidad_base) AS INTEGER) AS costo_centavos
FROM venta_detalle_lote vl
JOIN venta_detalle vd ON vd.id = vl.venta_detalle_id
JOIN v_costo_lote cl ON cl.lote_id = vl.lote_id;

CREATE VIEW v_lote_sin_costo AS
SELECT l.id AS lote_id, l.producto_id, l.numero
FROM lote l
WHERE l.estado <> 'ANULADO'
  AND EXISTS (SELECT 1 FROM movimiento_stock m WHERE m.lote_id = l.id AND m.tipo IN ('COMPRA','SALDO_INICIAL'))
  AND NOT EXISTS (SELECT 1 FROM v_costo_lote cl WHERE cl.lote_id = l.id);

-- Presentaciones cuyo precio vigente es menor que el costo de la última compra confirmada.
CREATE VIEW v_precio_bajo_costo AS
SELECT pr.id AS presentacion_id, pr.producto_id, pr.nombre, pp.precio_centavos,
       CAST(d.costo_neto_centavos AS REAL) / d.cantidad_base * pr.factor AS costo_presentacion_centavos
FROM presentacion pr
JOIN precio_presentacion pp ON pp.presentacion_id = pr.id
 AND pp.vigente_desde = (SELECT max(vigente_desde) FROM precio_presentacion
                         WHERE presentacion_id = pr.id AND vigente_desde <= datetime('now'))
JOIN compra_detalle d ON d.id = (
       SELECT d2.id FROM compra_detalle d2 JOIN compra c2 ON c2.id = d2.compra_id
       WHERE d2.producto_id = pr.producto_id AND c2.estado = 'CONFIRMADA' AND d2.costo_neto_centavos > 0
       ORDER BY c2.doc_fecha DESC, d2.id DESC LIMIT 1)
WHERE pr.activo = 1 AND pp.precio_centavos < CAST(d.costo_neto_centavos AS REAL) / d.cantidad_base * pr.factor;
