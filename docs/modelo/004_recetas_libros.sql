-- Borrador de diseño: recetas, libros de control (psicotrópicos y estupefacientes) y devoluciones sanitarias.
-- Se aplica después de 001, 002 y 003, con los mismos PRAGMA (foreign_keys y recursive_triggers = ON).
-- Los datos de pacientes y médicos son datos personales: se guardan solo los que exige el control.
--
-- Venta de productos con receta (continúa el orden de 003, todo en la misma transacción):
--   4b. dispensacion (receta_item <-> venta_detalle)   4c. venta_retiro
--   4d. asiento_libro por cada movimiento_stock de un producto con libro
--   8.  SELECT * FROM v_venta_descuadre WHERE venta_id = ?  -> debe estar vacío; si no, ROLLBACK.
-- Fuera de una venta (compras, bajas, ajustes), la aplicación consulta v_libro_descuadre.

---------------------------------------------------------------- Ajustes a 001

-- libro: NULL = el producto no va a libros oficiales.
ALTER TABLE categoria_control ADD COLUMN libro TEXT CHECK (libro IN ('PSICOTROPICOS','ESTUPEFACIENTES'));
UPDATE categoria_control SET libro = 'PSICOTROPICOS'   WHERE codigo = 'PSICOTROPICO';
UPDATE categoria_control SET libro = 'ESTUPEFACIENTES' WHERE codigo = 'ESTUPEFACIENTE';

ALTER TABLE producto ADD COLUMN cadena_frio INTEGER NOT NULL DEFAULT 0 CHECK (cadena_frio IN (0,1));

-- CUARENTENA y DESTRUCCION nunca permiten venta.
ALTER TABLE ubicacion ADD COLUMN tipo TEXT NOT NULL DEFAULT 'GENERAL'
  CHECK (tipo IN ('GENERAL','CUARENTENA','DESTRUCCION'))
  CHECK (tipo = 'GENERAL' OR permite_venta = 0);

---------------------------------------------------------------- Política de recetas

-- vigencia_dias NULL = sin definir: mientras falte, no se confirman ventas con ese tipo de receta.
-- Una instalación corresponde a una sucursal, así que la política es una por instalación. Si se atienden
-- varias sucursales o departamentos con reglas distintas, se añade sucursal_id a la clave.
-- Todo cambio exige usuario (modificado_por) y queda en politica_receta_historial.
CREATE TABLE politica_receta (
  tipo                     TEXT PRIMARY KEY CHECK (tipo IN ('SIMPLE','ARCHIVADA','VALORADA')),
  vigencia_dias            INTEGER CHECK (vigencia_dias >= 0),
  exige_retencion          INTEGER NOT NULL CHECK (exige_retencion IN (0,1)),
  exige_numero_formulario  INTEGER NOT NULL CHECK (exige_numero_formulario IN (0,1)),
  modificado_por           INTEGER REFERENCES usuario(id),
  modificado_en            TEXT
) STRICT;

-- Valores iniciales confirmados por el usuario (calendario). La valorada coincide con lo que indican fuentes de
-- AGEMED (5 días); las demás son valores de la farmacia, ajustables por el regente según el SEDES.
-- La receta simple no se retiene físicamente y no genera asiento en los libros.
INSERT INTO politica_receta (tipo, vigencia_dias, exige_retencion, exige_numero_formulario) VALUES
  ('SIMPLE',    15, 0, 0),
  ('ARCHIVADA', 10, 1, 0),
  ('VALORADA',  5,  1, 1);

CREATE TABLE politica_receta_historial (
  id                 INTEGER PRIMARY KEY,
  tipo               TEXT NOT NULL,
  vigencia_anterior  INTEGER,
  vigencia_nueva     INTEGER,
  retencion_anterior INTEGER NOT NULL,
  retencion_nueva    INTEGER NOT NULL,
  formulario_anterior INTEGER NOT NULL,
  formulario_nuevo   INTEGER NOT NULL,
  modificado_por     INTEGER NOT NULL REFERENCES usuario(id),
  modificado_en      TEXT NOT NULL
) STRICT;

CREATE TRIGGER tg_politica_requiere_usuario BEFORE UPDATE ON politica_receta
WHEN NEW.modificado_por IS NULL OR NEW.modificado_en IS NULL OR NEW.tipo <> OLD.tipo
BEGIN SELECT RAISE(ABORT, 'Indique el usuario y la fecha del cambio; el tipo no se modifica'); END;

CREATE TRIGGER tg_politica_historial AFTER UPDATE ON politica_receta
BEGIN
  INSERT INTO politica_receta_historial (tipo, vigencia_anterior, vigencia_nueva, retencion_anterior, retencion_nueva,
                                         formulario_anterior, formulario_nuevo, modificado_por, modificado_en)
  VALUES (NEW.tipo, OLD.vigencia_dias, NEW.vigencia_dias, OLD.exige_retencion, NEW.exige_retencion,
          OLD.exige_numero_formulario, NEW.exige_numero_formulario, NEW.modificado_por, NEW.modificado_en);
END;

CREATE TRIGGER tg_politica_sin_delete BEFORE DELETE ON politica_receta
BEGIN SELECT RAISE(ABORT, 'La política no se elimina'); END;
CREATE TRIGGER tg_politica_hist_sin_update BEFORE UPDATE ON politica_receta_historial
BEGIN SELECT RAISE(ABORT, 'El historial no se edita'); END;
CREATE TRIGGER tg_politica_hist_sin_delete BEFORE DELETE ON politica_receta_historial
BEGIN SELECT RAISE(ABORT, 'El historial no se elimina'); END;

---------------------------------------------------------------- Recetas

CREATE TABLE receta (
  id                       INTEGER PRIMARY KEY,
  tipo                     TEXT NOT NULL REFERENCES politica_receta(tipo),
  numero_formulario        TEXT,            -- número oficial del formulario, si lo tiene
  fecha_emision            TEXT NOT NULL CHECK (fecha_emision IS date(fecha_emision)),
  medico_nombre            TEXT NOT NULL CHECK (length(trim(medico_nombre)) > 0),
  medico_matricula         TEXT NOT NULL CHECK (length(trim(medico_matricula)) > 0),
  paciente_nombre          TEXT NOT NULL CHECK (length(trim(paciente_nombre)) > 0),
  paciente_tipo_documento  TEXT NOT NULL DEFAULT 'CI' CHECK (length(trim(paciente_tipo_documento)) > 0),
  paciente_documento       TEXT NOT NULL CHECK (length(trim(paciente_documento)) > 0),
  retenida                 INTEGER NOT NULL DEFAULT 0 CHECK (retenida IN (0,1)),
  codigo_archivo           TEXT,            -- correlativo del archivo físico o digital
  referencia_digital       TEXT,            -- ruta o identificador de la copia digital
  estado                   TEXT NOT NULL DEFAULT 'REGISTRADA' CHECK (estado IN ('REGISTRADA','ANULADA')),
  motivo_anulacion         TEXT,
  registrada_por           INTEGER NOT NULL REFERENCES usuario(id),
  registrada_en            TEXT NOT NULL DEFAULT (datetime('now')),
  CHECK (fecha_emision <= date(registrada_en, '-4 hours')),
  CHECK (retenida = 0 OR length(trim(coalesce(codigo_archivo,''))) > 0),
  CHECK (estado = 'REGISTRADA' OR length(trim(coalesce(motivo_anulacion,''))) > 0)
) STRICT;

CREATE UNIQUE INDEX ux_receta_formulario ON receta (tipo, numero_formulario) WHERE numero_formulario IS NOT NULL;
CREATE UNIQUE INDEX ux_receta_archivo ON receta (codigo_archivo) WHERE codigo_archivo IS NOT NULL;
CREATE INDEX ix_receta_paciente ON receta (paciente_documento);

CREATE TRIGGER tg_receta_politica BEFORE INSERT ON receta
WHEN EXISTS (SELECT 1 FROM politica_receta p WHERE p.tipo = NEW.tipo
             AND ((p.exige_retencion = 1 AND NEW.retenida = 0)
               OR (p.exige_numero_formulario = 1 AND length(trim(coalesce(NEW.numero_formulario,''))) = 0)))
BEGIN SELECT RAISE(ABORT, 'La receta no cumple la política: debe retenerse o falta el número de formulario'); END;

-- Solo se puede anular (con motivo y sin uso); nada más se edita.
CREATE TRIGGER tg_receta_update BEFORE UPDATE ON receta
WHEN NOT (OLD.estado = 'REGISTRADA' AND NEW.estado = 'ANULADA'
  AND NEW.id IS OLD.id AND NEW.tipo IS OLD.tipo AND NEW.numero_formulario IS OLD.numero_formulario
  AND NEW.fecha_emision IS OLD.fecha_emision AND NEW.medico_nombre IS OLD.medico_nombre
  AND NEW.medico_matricula IS OLD.medico_matricula AND NEW.paciente_nombre IS OLD.paciente_nombre
  AND NEW.paciente_tipo_documento IS OLD.paciente_tipo_documento AND NEW.paciente_documento IS OLD.paciente_documento
  AND NEW.retenida IS OLD.retenida AND NEW.codigo_archivo IS OLD.codigo_archivo
  AND NEW.referencia_digital IS OLD.referencia_digital AND NEW.registrada_por IS OLD.registrada_por
  AND NEW.registrada_en IS OLD.registrada_en)
BEGIN SELECT RAISE(ABORT, 'Una receta solo puede pasar de REGISTRADA a ANULADA'); END;

CREATE TRIGGER tg_receta_anular_sin_uso BEFORE UPDATE OF estado ON receta
WHEN NEW.estado = 'ANULADA' AND EXISTS (
  SELECT 1 FROM dispensacion x
  JOIN receta_item ri ON ri.id = x.receta_item_id
  JOIN venta_detalle d ON d.id = x.venta_detalle_id
  JOIN venta v ON v.id = d.venta_id
  WHERE ri.receta_id = OLD.id AND v.estado = 'COMPLETADA')
BEGIN SELECT RAISE(ABORT, 'La receta ya se dispensó en una venta: anule primero la venta'); END;

CREATE TRIGGER tg_receta_sin_delete BEFORE DELETE ON receta
BEGIN SELECT RAISE(ABORT, 'Las recetas no se eliminan'); END;

-- Lo prescrito, por principio activo y en la unidad base del producto que se despacha.
CREATE TABLE receta_item (
  id                   INTEGER PRIMARY KEY,
  receta_id            INTEGER NOT NULL REFERENCES receta(id),
  principio_activo_id  INTEGER NOT NULL REFERENCES principio_activo(id),
  cantidad_base        INTEGER NOT NULL CHECK (cantidad_base >= 1),
  UNIQUE (receta_id, principio_activo_id)
) STRICT;

CREATE TRIGGER tg_ritem_sin_update BEFORE UPDATE ON receta_item
BEGIN SELECT RAISE(ABORT, 'Lo prescrito no se edita'); END;
CREATE TRIGGER tg_ritem_sin_delete BEFORE DELETE ON receta_item
BEGIN SELECT RAISE(ABORT, 'Lo prescrito no se elimina'); END;

---------------------------------------------------------------- Dispensación y retirante

CREATE TABLE dispensacion (
  id                INTEGER PRIMARY KEY,
  receta_item_id    INTEGER NOT NULL REFERENCES receta_item(id),
  venta_detalle_id  INTEGER NOT NULL REFERENCES venta_detalle(id),
  cantidad_base     INTEGER NOT NULL CHECK (cantidad_base >= 1),
  UNIQUE (receta_item_id, venta_detalle_id)
) STRICT;

CREATE TRIGGER tg_disp_principio BEFORE INSERT ON dispensacion
WHEN NOT EXISTS (
  SELECT 1 FROM receta_item ri
  JOIN venta_detalle d ON d.id = NEW.venta_detalle_id
  JOIN producto_principio_activo a ON a.producto_id = d.producto_id AND a.principio_activo_id = ri.principio_activo_id
  WHERE ri.id = NEW.receta_item_id)
BEGIN SELECT RAISE(ABORT, 'El producto vendido no contiene el principio activo recetado'); END;

CREATE TRIGGER tg_disp_cantidad_receta BEFORE INSERT ON dispensacion
WHEN coalesce((SELECT sum(x.cantidad_base) FROM dispensacion x
               JOIN venta_detalle d ON d.id = x.venta_detalle_id
               JOIN venta v ON v.id = d.venta_id
               WHERE x.receta_item_id = NEW.receta_item_id AND v.estado = 'COMPLETADA'), 0)
     + NEW.cantidad_base > (SELECT cantidad_base FROM receta_item WHERE id = NEW.receta_item_id)
BEGIN SELECT RAISE(ABORT, 'La cantidad despachada supera lo prescrito'); END;

CREATE TRIGGER tg_disp_cantidad_linea BEFORE INSERT ON dispensacion
WHEN coalesce((SELECT sum(cantidad_base) FROM dispensacion WHERE venta_detalle_id = NEW.venta_detalle_id), 0)
     + NEW.cantidad_base > (SELECT cantidad_base FROM venta_detalle WHERE id = NEW.venta_detalle_id)
BEGIN SELECT RAISE(ABORT, 'La dispensación supera la cantidad de la línea'); END;

CREATE TRIGGER tg_disp_sin_update BEFORE UPDATE ON dispensacion
BEGIN SELECT RAISE(ABORT, 'Las dispensaciones no se editan'); END;
CREATE TRIGGER tg_disp_sin_delete BEFORE DELETE ON dispensacion
BEGIN SELECT RAISE(ABORT, 'Las dispensaciones no se eliminan'); END;

-- Persona que retira en caja (puede no ser el paciente).
CREATE TABLE venta_retiro (
  venta_id        INTEGER PRIMARY KEY REFERENCES venta(id),
  nombre          TEXT NOT NULL CHECK (length(trim(nombre)) > 0),
  tipo_documento  TEXT NOT NULL DEFAULT 'CI' CHECK (length(trim(tipo_documento)) > 0),
  documento       TEXT NOT NULL CHECK (length(trim(documento)) > 0),
  relacion        TEXT NOT NULL CHECK (relacion IN ('PACIENTE','FAMILIAR','REPRESENTANTE','OTRO'))
) STRICT;

CREATE TRIGGER tg_retiro_sin_update BEFORE UPDATE ON venta_retiro
BEGIN SELECT RAISE(ABORT, 'Los datos de retiro no se editan'); END;
CREATE TRIGGER tg_retiro_sin_delete BEFORE DELETE ON venta_retiro
BEGIN SELECT RAISE(ABORT, 'Los datos de retiro no se eliminan'); END;

---------------------------------------------------------------- Libros oficiales

-- Una fila por movimiento de stock de un producto con libro, en orden correlativo por libro.
CREATE TABLE asiento_libro (
  id                   INTEGER PRIMARY KEY,
  libro                TEXT NOT NULL CHECK (libro IN ('PSICOTROPICOS','ESTUPEFACIENTES')),
  numero               INTEGER NOT NULL CHECK (numero > 0),
  fecha_hora           TEXT NOT NULL DEFAULT (datetime('now')),
  tipo                 TEXT NOT NULL CHECK (tipo IN
                         ('SALDO_INICIAL','INGRESO','EGRESO_VENTA','DEVOLUCION_CLIENTE','BAJA','DEVOLUCION_PROVEEDOR','AJUSTE')),
  producto_id          INTEGER NOT NULL REFERENCES producto(id),
  lote_id              INTEGER NOT NULL REFERENCES lote(id),
  cantidad_base        INTEGER NOT NULL CHECK (cantidad_base <> 0),
  saldo_base           INTEGER NOT NULL CHECK (saldo_base >= 0),  -- saldo del producto en este libro
  movimiento_stock_id  INTEGER NOT NULL UNIQUE REFERENCES movimiento_stock(id),
  venta_detalle_id     INTEGER REFERENCES venta_detalle(id),
  receta_id            INTEGER REFERENCES receta(id),
  documento_referencia TEXT,   -- autorización/factura de compra, acta de destrucción, etc.
  motivo               TEXT,
  usuario_id           INTEGER NOT NULL REFERENCES usuario(id),
  UNIQUE (libro, numero),
  CHECK (tipo NOT IN ('SALDO_INICIAL','INGRESO','DEVOLUCION_CLIENTE') OR cantidad_base > 0),
  CHECK (tipo NOT IN ('EGRESO_VENTA','BAJA','DEVOLUCION_PROVEEDOR') OR cantidad_base < 0),
  CHECK (tipo <> 'EGRESO_VENTA' OR (venta_detalle_id IS NOT NULL AND receta_id IS NOT NULL)),
  CHECK (tipo NOT IN ('INGRESO','BAJA','DEVOLUCION_PROVEEDOR') OR length(trim(coalesce(documento_referencia,''))) > 0),
  CHECK (tipo <> 'AJUSTE' OR length(trim(coalesce(motivo,''))) > 0)
) STRICT;

CREATE INDEX ix_asiento_producto ON asiento_libro (libro, producto_id, id);

-- El asiento debe reflejar exactamente su movimiento de stock y el libro del producto.
CREATE TRIGGER tg_asiento_movimiento BEFORE INSERT ON asiento_libro
WHEN NOT EXISTS (
  SELECT 1 FROM movimiento_stock m
  JOIN lote l ON l.id = m.lote_id
  JOIN producto p ON p.id = l.producto_id
  JOIN categoria_control c ON c.id = p.categoria_control_id
  WHERE m.id = NEW.movimiento_stock_id AND m.lote_id = NEW.lote_id AND l.producto_id = NEW.producto_id
    AND c.libro = NEW.libro AND m.cantidad = NEW.cantidad_base
    AND ((NEW.tipo = 'SALDO_INICIAL' AND m.tipo = 'SALDO_INICIAL')
      OR (NEW.tipo = 'INGRESO' AND m.tipo = 'COMPRA')
      OR (NEW.tipo = 'EGRESO_VENTA' AND m.tipo = 'VENTA')
      OR (NEW.tipo = 'DEVOLUCION_CLIENTE' AND m.tipo = 'DEVOLUCION_CLIENTE')
      OR (NEW.tipo = 'BAJA' AND m.tipo IN ('BAJA_VENCIMIENTO','BAJA_DANO'))
      OR (NEW.tipo = 'DEVOLUCION_PROVEEDOR' AND m.tipo = 'DEVOLUCION_PROVEEDOR')
      OR (NEW.tipo = 'AJUSTE' AND m.tipo = 'AJUSTE')))
BEGIN SELECT RAISE(ABORT, 'El asiento no coincide con su movimiento de stock o con el libro del producto'); END;

CREATE TRIGGER tg_asiento_correlativo BEFORE INSERT ON asiento_libro
WHEN NEW.numero <> coalesce((SELECT max(numero) FROM asiento_libro WHERE libro = NEW.libro), 0) + 1
BEGIN SELECT RAISE(ABORT, 'El número de asiento debe ser el siguiente del libro, sin saltos'); END;

CREATE TRIGGER tg_asiento_saldo BEFORE INSERT ON asiento_libro
WHEN NEW.saldo_base <> coalesce((SELECT saldo_base FROM asiento_libro
                                 WHERE libro = NEW.libro AND producto_id = NEW.producto_id
                                 ORDER BY id DESC LIMIT 1), 0) + NEW.cantidad_base
BEGIN SELECT RAISE(ABORT, 'El saldo del asiento no coincide con el saldo anterior más la cantidad'); END;

-- Un egreso por venta debe corresponder a la línea vendida y a una receta dispensada en ella.
CREATE TRIGGER tg_asiento_egreso BEFORE INSERT ON asiento_libro
WHEN NEW.tipo = 'EGRESO_VENTA' AND NOT EXISTS (
  SELECT 1 FROM movimiento_stock m
  JOIN dispensacion x ON x.venta_detalle_id = NEW.venta_detalle_id
  JOIN receta_item ri ON ri.id = x.receta_item_id AND ri.receta_id = NEW.receta_id
  WHERE m.id = NEW.movimiento_stock_id AND m.referencia_tipo = 'VENTA_DETALLE'
    AND m.referencia_id = NEW.venta_detalle_id)
BEGIN SELECT RAISE(ABORT, 'El egreso no coincide con la línea vendida o con una receta dispensada en ella'); END;

CREATE TRIGGER tg_asiento_sin_update BEFORE UPDATE ON asiento_libro
BEGIN SELECT RAISE(ABORT, 'Los asientos de los libros no se editan'); END;
CREATE TRIGGER tg_asiento_sin_delete BEFORE DELETE ON asiento_libro
BEGIN SELECT RAISE(ABORT, 'Los asientos de los libros no se eliminan'); END;

---------------------------------------------------------------- Devoluciones sanitarias

-- Lo devuelto de un producto con libro o cadena de frío no vuelve al stock vendible.
CREATE TRIGGER tg_dev_sanitaria BEFORE INSERT ON devolucion_detalle_lote
WHEN EXISTS (
       SELECT 1 FROM venta_detalle_lote vl
       JOIN lote l ON l.id = vl.lote_id
       JOIN producto p ON p.id = l.producto_id
       JOIN categoria_control c ON c.id = p.categoria_control_id
       WHERE vl.id = NEW.venta_detalle_lote_id AND (p.cadena_frio = 1 OR c.libro IS NOT NULL))
 AND (SELECT tipo FROM ubicacion WHERE id = NEW.ubicacion_id) = 'GENERAL'
BEGIN SELECT RAISE(ABORT, 'Lo devuelto de un controlado o de cadena de frío debe ir a cuarentena o destrucción'); END;

-- Desde cuarentena o destrucción, estos productos solo salen por baja, ajuste o devolución al proveedor.
CREATE TRIGGER tg_stock_restringido_sale BEFORE INSERT ON movimiento_stock
WHEN NEW.cantidad < 0
 AND NEW.tipo NOT IN ('BAJA_VENCIMIENTO','BAJA_DANO','AJUSTE','DEVOLUCION_PROVEEDOR')
 AND (SELECT tipo FROM ubicacion WHERE id = NEW.ubicacion_id) <> 'GENERAL'
 AND EXISTS (SELECT 1 FROM lote l JOIN producto p ON p.id = l.producto_id
             JOIN categoria_control c ON c.id = p.categoria_control_id
             WHERE l.id = NEW.lote_id AND (p.cadena_frio = 1 OR c.libro IS NOT NULL))
BEGIN SELECT RAISE(ABORT, 'Un controlado o producto de cadena de frío en cuarentena solo puede darse de baja'); END;

---------------------------------------------------------------- Vistas

-- Nivel de receta que exige cada producto. Un antimicrobiano exige al menos receta simple.
CREATE VIEW v_requisito_receta AS
SELECT p.id AS producto_id,
       CASE WHEN c.tipo_receta IN ('ARCHIVADA','VALORADA') THEN c.tipo_receta
            WHEN c.tipo_receta = 'SIMPLE' OR p.es_antimicrobiano = 1 THEN 'SIMPLE'
            ELSE 'NINGUNA' END AS nivel,
       c.libro AS libro
FROM producto p JOIN categoria_control c ON c.id = p.categoria_control_id;

-- Cada dispensación con los datos de su receta y la política aplicable.
CREATE VIEW v_dispensacion_detalle AS
SELECT d.venta_id, d.id AS detalle_id, r.id AS receta_id, r.tipo AS receta_tipo, r.estado,
       r.fecha_emision, v.fecha_local, pr.vigencia_dias, q.nivel
FROM dispensacion x
JOIN receta_item ri ON ri.id = x.receta_item_id
JOIN receta r ON r.id = ri.receta_id
JOIN venta_detalle d ON d.id = x.venta_detalle_id
JOIN venta v ON v.id = d.venta_id
JOIN politica_receta pr ON pr.tipo = r.tipo
JOIN v_requisito_receta q ON q.producto_id = d.producto_id;

-- Inconsistencias de recetas y libros de una venta.
CREATE VIEW v_venta_descuadre_recetas AS
SELECT d.venta_id AS venta_id, 'LINEA_SIN_RECETA' AS problema, d.id AS detalle_id
FROM venta_detalle d JOIN v_requisito_receta q ON q.producto_id = d.producto_id
WHERE q.nivel <> 'NINGUNA'
  AND d.cantidad_base <> coalesce((SELECT sum(cantidad_base) FROM dispensacion WHERE venta_detalle_id = d.id), 0)
UNION ALL
SELECT v.id, 'RETIRANTE_FALTANTE', NULL
FROM venta v
WHERE EXISTS (SELECT 1 FROM venta_detalle d JOIN v_requisito_receta q ON q.producto_id = d.producto_id
              WHERE d.venta_id = v.id AND q.nivel <> 'NINGUNA')
  AND NOT EXISTS (SELECT 1 FROM venta_retiro r WHERE r.venta_id = v.id)
UNION ALL
SELECT venta_id, 'RECETA_ANULADA', detalle_id FROM v_dispensacion_detalle WHERE nivel <> 'NINGUNA' AND estado <> 'REGISTRADA'
UNION ALL
SELECT venta_id, 'RECETA_FUTURA', detalle_id FROM v_dispensacion_detalle WHERE nivel <> 'NINGUNA' AND fecha_emision > fecha_local
UNION ALL
SELECT venta_id, 'VIGENCIA_NO_CONFIGURADA', detalle_id FROM v_dispensacion_detalle
WHERE nivel <> 'NINGUNA' AND vigencia_dias IS NULL
UNION ALL
SELECT venta_id, 'RECETA_VENCIDA', detalle_id FROM v_dispensacion_detalle
WHERE nivel <> 'NINGUNA' AND vigencia_dias IS NOT NULL
  AND date(fecha_emision, '+' || vigencia_dias || ' days') < fecha_local
UNION ALL
SELECT venta_id, 'RECETA_DE_TIPO_INSUFICIENTE', detalle_id FROM v_dispensacion_detalle
WHERE nivel IN ('ARCHIVADA','VALORADA') AND receta_tipo <> nivel
UNION ALL
SELECT d.venta_id, 'LIBRO_FALTANTE', d.id
FROM venta_detalle_lote t
JOIN venta_detalle d ON d.id = t.venta_detalle_id
JOIN v_requisito_receta q ON q.producto_id = d.producto_id
WHERE q.libro IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM asiento_libro a WHERE a.movimiento_stock_id = t.movimiento_stock_id)
UNION ALL
SELECT dv.venta_id, 'LIBRO_FALTANTE_EN_DEVOLUCION', dd.venta_detalle_id
FROM devolucion_detalle_lote dl
JOIN devolucion_detalle dd ON dd.id = dl.devolucion_detalle_id
JOIN devolucion dv ON dv.id = dd.devolucion_id
JOIN venta_detalle d ON d.id = dd.venta_detalle_id
JOIN v_requisito_receta q ON q.producto_id = d.producto_id
WHERE q.libro IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM asiento_libro a WHERE a.movimiento_stock_id = dl.movimiento_stock_id);

-- Vista que consulta la aplicación: base de 003 más recetas y libros. 005 la amplía con la parte fiscal.
DROP VIEW v_venta_descuadre;
CREATE VIEW v_venta_descuadre AS
SELECT venta_id, problema, detalle_id FROM v_venta_descuadre_base
UNION ALL
SELECT venta_id, problema, detalle_id FROM v_venta_descuadre_recetas;

-- Inconsistencias de los libros fuera de una venta (compras, bajas, ajustes).
CREATE VIEW v_libro_descuadre AS
SELECT m.id AS movimiento_stock_id, p.id AS producto_id, 'MOVIMIENTO_SIN_ASIENTO' AS problema
FROM movimiento_stock m
JOIN lote l ON l.id = m.lote_id
JOIN producto p ON p.id = l.producto_id
JOIN categoria_control c ON c.id = p.categoria_control_id
WHERE c.libro IS NOT NULL AND m.tipo <> 'TRASLADO'
  AND NOT EXISTS (SELECT 1 FROM asiento_libro a WHERE a.movimiento_stock_id = m.id)
UNION ALL
SELECT NULL, p.id, 'SALDO_DEL_LIBRO_NO_COINCIDE_CON_EL_STOCK'
FROM producto p JOIN categoria_control c ON c.id = p.categoria_control_id
WHERE c.libro IS NOT NULL
  AND coalesce((SELECT saldo_base FROM asiento_libro WHERE producto_id = p.id ORDER BY id DESC LIMIT 1), 0)
   <> coalesce((SELECT sum(e.cantidad) FROM existencia e JOIN lote l ON l.id = e.lote_id WHERE l.producto_id = p.id), 0);

-- Kardex oficial listo para consultar o exportar. El formato de los informes al SEDES debe validarse aparte.
CREATE VIEW v_libro_kardex AS
SELECT a.libro, a.numero, a.fecha_hora, date(a.fecha_hora, '-4 hours') AS fecha_local, a.tipo,
       p.codigo_interno, p.nombre_comercial, l.numero AS lote, l.fecha_vencimiento,
       a.cantidad_base, a.saldo_base, a.documento_referencia, a.motivo,
       r.tipo AS receta_tipo, r.numero_formulario, r.codigo_archivo, r.fecha_emision,
       r.medico_nombre, r.medico_matricula, r.paciente_nombre, r.paciente_documento,
       vr.nombre AS retira_nombre, vr.documento AS retira_documento, v.numero AS venta_numero
FROM asiento_libro a
JOIN producto p ON p.id = a.producto_id
JOIN lote l ON l.id = a.lote_id
LEFT JOIN receta r ON r.id = a.receta_id
LEFT JOIN venta_detalle d ON d.id = a.venta_detalle_id
LEFT JOIN venta v ON v.id = d.venta_id
LEFT JOIN venta_retiro vr ON vr.venta_id = v.id;

-- Resumen por mes y producto; el saldo inicial es el saldo final del mes anterior.
CREATE VIEW v_libro_informe_mensual AS
SELECT g.libro, g.periodo, g.producto_id,
       sum(CASE WHEN g.tipo IN ('SALDO_INICIAL','INGRESO') THEN g.cantidad_base ELSE 0 END) AS ingresos,
       -sum(CASE WHEN g.tipo = 'EGRESO_VENTA' THEN g.cantidad_base ELSE 0 END) AS egresos_ventas,
       sum(CASE WHEN g.tipo = 'DEVOLUCION_CLIENTE' THEN g.cantidad_base ELSE 0 END) AS devoluciones_cliente,
       -sum(CASE WHEN g.tipo = 'BAJA' THEN g.cantidad_base ELSE 0 END) AS bajas,
       sum(CASE WHEN g.tipo IN ('AJUSTE','DEVOLUCION_PROVEEDOR') THEN g.cantidad_base ELSE 0 END) AS otros,
       (SELECT a2.saldo_base FROM asiento_libro a2
        WHERE a2.libro = g.libro AND a2.producto_id = g.producto_id
          AND strftime('%Y-%m', date(a2.fecha_hora, '-4 hours')) = g.periodo
        ORDER BY a2.id DESC LIMIT 1) AS saldo_final
FROM (SELECT libro, producto_id, tipo, cantidad_base,
             strftime('%Y-%m', date(fecha_hora, '-4 hours')) AS periodo FROM asiento_libro) g
GROUP BY g.libro, g.periodo, g.producto_id;
