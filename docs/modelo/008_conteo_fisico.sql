-- 008: conteo físico por ubicación. Se aplica después de 001 a 007.
-- Un conteo lista los lotes de una ubicación, se anota lo que hay en el estante y, al cerrarlo, cada
-- diferencia contra el saldo de ese momento se registra como un movimiento AJUSTE que apunta al conteo.
-- El conteo cerrado, con sus líneas, es el acta.

CREATE TABLE conteo (
  id            INTEGER PRIMARY KEY,
  ubicacion_id  INTEGER NOT NULL REFERENCES ubicacion(id),
  estado        TEXT NOT NULL DEFAULT 'ABIERTO' CHECK (estado IN ('ABIERTO','CERRADO','CANCELADO')),
  creado_por    INTEGER NOT NULL REFERENCES usuario(id),
  creado_en     TEXT NOT NULL,
  cerrado_por   INTEGER REFERENCES usuario(id),
  cerrado_en    TEXT,
  observacion   TEXT,
  CHECK ((estado = 'ABIERTO') = (cerrado_en IS NULL)),
  CHECK (estado <> 'CERRADO' OR cerrado_por IS NOT NULL)
) STRICT;

-- Un solo conteo abierto por ubicación: dos conteos a la vez ajustarían dos veces.
CREATE UNIQUE INDEX ux_conteo_abierto ON conteo (ubicacion_id) WHERE estado = 'ABIERTO';

CREATE TRIGGER tg_conteo_final BEFORE UPDATE ON conteo
WHEN OLD.estado <> 'ABIERTO'
BEGIN SELECT RAISE(ABORT, 'Un conteo cerrado o cancelado no se modifica'); END;

CREATE TRIGGER tg_conteo_identidad BEFORE UPDATE OF ubicacion_id, creado_por, creado_en ON conteo
BEGIN SELECT RAISE(ABORT, 'La ubicación y el autor de un conteo no cambian'); END;

CREATE TRIGGER tg_conteo_sin_delete BEFORE DELETE ON conteo
BEGIN SELECT RAISE(ABORT, 'Los conteos no se eliminan; se cancelan'); END;

CREATE TABLE conteo_linea (
  conteo_id            INTEGER NOT NULL REFERENCES conteo(id),
  lote_id              INTEGER NOT NULL REFERENCES lote(id),
  contado              INTEGER CHECK (contado IS NULL OR contado >= 0),   -- NULL: todavía no contado
  sistema_al_cerrar    INTEGER,                                          -- saldo del lote en la ubicación al cerrar
  movimiento_stock_id  INTEGER UNIQUE REFERENCES movimiento_stock(id),   -- el AJUSTE, si hubo diferencia
  PRIMARY KEY (conteo_id, lote_id)
) STRICT;

-- Las líneas solo cambian mientras el conteo está abierto, salvo el cierre que completa saldo y ajuste.
CREATE TRIGGER tg_conteo_linea_insert BEFORE INSERT ON conteo_linea
WHEN (SELECT estado FROM conteo WHERE id = NEW.conteo_id) <> 'ABIERTO'
BEGIN SELECT RAISE(ABORT, 'El conteo ya no está abierto'); END;

CREATE TRIGGER tg_conteo_linea_update BEFORE UPDATE ON conteo_linea
WHEN (SELECT estado FROM conteo WHERE id = OLD.conteo_id) <> 'ABIERTO'
  OR NEW.conteo_id <> OLD.conteo_id OR NEW.lote_id <> OLD.lote_id
BEGIN SELECT RAISE(ABORT, 'El conteo ya no está abierto'); END;

CREATE TRIGGER tg_conteo_linea_delete BEFORE DELETE ON conteo_linea
WHEN (SELECT estado FROM conteo WHERE id = OLD.conteo_id) <> 'ABIERTO'
BEGIN SELECT RAISE(ABORT, 'El conteo ya no está abierto'); END;

-- El ajuste de una línea debe ser el AJUSTE de ese lote, en la ubicación del conteo, por la diferencia
-- exacta entre lo contado y el saldo al cerrar, y apuntar al conteo.
CREATE TRIGGER tg_conteo_linea_ajuste BEFORE UPDATE OF movimiento_stock_id ON conteo_linea
WHEN NEW.movimiento_stock_id IS NOT NULL AND NOT EXISTS (
       SELECT 1 FROM movimiento_stock m JOIN conteo c ON c.id = NEW.conteo_id
       WHERE m.id = NEW.movimiento_stock_id AND m.tipo = 'AJUSTE' AND m.lote_id = NEW.lote_id
         AND m.ubicacion_id = c.ubicacion_id AND m.cantidad = NEW.contado - NEW.sistema_al_cerrar
         AND m.referencia_tipo = 'CONTEO' AND m.referencia_id = NEW.conteo_id)
BEGIN SELECT RAISE(ABORT, 'El ajuste no coincide con la diferencia del conteo'); END;

-- Controles de un conteo cerrado. La aplicación cierra solo si no devuelve filas para él.
CREATE VIEW v_conteo_descuadre AS
SELECT c.id AS conteo_id, 'LINEA_SIN_CONTAR' AS problema, l.lote_id
FROM conteo c JOIN conteo_linea l ON l.conteo_id = c.id
WHERE c.estado = 'CERRADO' AND (l.contado IS NULL OR l.sistema_al_cerrar IS NULL)
UNION ALL
SELECT c.id, 'DIFERENCIA_SIN_AJUSTE', l.lote_id
FROM conteo c JOIN conteo_linea l ON l.conteo_id = c.id
WHERE c.estado = 'CERRADO' AND l.contado <> l.sistema_al_cerrar AND l.movimiento_stock_id IS NULL
UNION ALL
SELECT c.id, 'SALDO_NO_COINCIDE_CON_LO_CONTADO', l.lote_id
FROM conteo c JOIN conteo_linea l ON l.conteo_id = c.id
WHERE c.estado = 'CERRADO' AND c.id = (SELECT max(x.id) FROM conteo x WHERE x.ubicacion_id = c.ubicacion_id AND x.estado = 'CERRADO')
  AND coalesce((SELECT e.cantidad FROM existencia e WHERE e.lote_id = l.lote_id AND e.ubicacion_id = c.ubicacion_id), 0) <> l.contado
  AND NOT EXISTS (SELECT 1 FROM movimiento_stock m WHERE m.lote_id = l.lote_id AND m.ubicacion_id = c.ubicacion_id
                  AND m.fecha_hora > c.cerrado_en);
