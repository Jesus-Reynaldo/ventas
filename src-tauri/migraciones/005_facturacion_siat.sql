-- Borrador de diseño: facturación electrónica SIAT (Bolivia), documento sector Compra y Venta.
-- Se aplica después de 001 a 004, con los mismos PRAGMA (foreign_keys y recursive_triggers = ON).
-- Dinero en centavos; el XML y los servicios del SIN usan dos decimales (HALF-UP).
-- Fechas y horas del SIAT: hora local de Bolivia, 'YYYY-MM-DDTHH:MM:SS.mmm'.
-- NINGÚN secreto vive en la base: el token delegado y el certificado se guardan en el almacén seguro del
-- sistema operativo y aquí solo hay una referencia.
--
-- Flujo de una venta en modo FISCAL:
--   1. Confirmar la venta (003/004) y crear su documento_fiscal con estado GENERADA, su detalle y su XML,
--      en la misma transacción. v_venta_descuadre debe quedar vacía.
--   2. Fuera de la transacción: enviar por el outbox (siat_envio) y registrar la respuesta (901, 904 o 908).
--   3. Si el estado es 904 (observado), la factura queda OBSERVADA y se emite otra con un número nuevo.
-- Las páginas del SIN no describen un procedimiento para el rechazo; ver el documento.

---------------------------------------------------------------- Configuración fiscal

-- Cada cambio es una versión nueva. La vigente en una fecha es la última con vigente_desde anterior.
CREATE TABLE config_fiscal (
  id                                   INTEGER PRIMARY KEY,
  vigente_desde                        TEXT NOT NULL UNIQUE,   -- fecha_hora UTC
  modo_facturacion                     TEXT NOT NULL CHECK (modo_facturacion IN ('FISCAL','SIN_FACTURA')),
  nit                                  TEXT,
  razon_social                         TEXT,
  codigo_ambiente                      INTEGER CHECK (codigo_ambiente IN (1,2)),   -- 1 producción, 2 pruebas y piloto
  codigo_modalidad                     INTEGER CHECK (codigo_modalidad IN (1,2)),  -- 1 electrónica, 2 computarizada
  codigo_sistema                       TEXT,
  referencia_token                     TEXT,
  referencia_certificado               TEXT,
  horas_registro_evento                INTEGER NOT NULL DEFAULT 48 CHECK (horas_registro_evento > 0),
  horas_envio_offline                  INTEGER NOT NULL DEFAULT 48 CHECK (horas_envio_offline > 0),
  horas_registro_contingencia_manual   INTEGER NOT NULL DEFAULT 72 CHECK (horas_registro_contingencia_manual > 0),
  horas_extension_cufd                 INTEGER NOT NULL DEFAULT 72 CHECK (horas_extension_cufd > 0),
  dias_alerta_cuis                     INTEGER NOT NULL DEFAULT 5 CHECK (dias_alerta_cuis > 0),
  tasa_credito_debito_pb               INTEGER NOT NULL DEFAULT 1300 CHECK (tasa_credito_debito_pb > 0),
  creado_por                           INTEGER NOT NULL REFERENCES usuario(id),
  CHECK (modo_facturacion = 'SIN_FACTURA' OR (
         length(trim(coalesce(nit,''))) > 0 AND length(trim(coalesce(razon_social,''))) > 0
         AND codigo_ambiente IS NOT NULL AND codigo_modalidad IS NOT NULL
         AND length(trim(coalesce(codigo_sistema,''))) > 0 AND length(trim(coalesce(referencia_token,''))) > 0)),
  CHECK (modo_facturacion = 'SIN_FACTURA' OR codigo_modalidad <> 1
         OR length(trim(coalesce(referencia_certificado,''))) > 0)
) STRICT;

CREATE TRIGGER tg_config_sin_update BEFORE UPDATE ON config_fiscal
BEGIN SELECT RAISE(ABORT, 'La configuración fiscal no se edita: cree otra versión'); END;
CREATE TRIGGER tg_config_sin_delete BEFORE DELETE ON config_fiscal
BEGIN SELECT RAISE(ABORT, 'La configuración fiscal no se elimina'); END;

CREATE VIEW v_config_fiscal_vigente AS
SELECT * FROM config_fiscal WHERE vigente_desde <= datetime('now') ORDER BY vigente_desde DESC LIMIT 1;

CREATE TABLE sucursal_fiscal (
  id               INTEGER PRIMARY KEY,
  codigo_sucursal  INTEGER NOT NULL UNIQUE CHECK (codigo_sucursal >= 0),   -- 0 = casa matriz
  nombre           TEXT NOT NULL CHECK (length(trim(nombre)) > 0),
  direccion        TEXT NOT NULL CHECK (length(trim(direccion)) > 0),
  municipio        TEXT NOT NULL CHECK (length(trim(municipio)) > 0),
  telefono         TEXT,
  activo           INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0,1))
) STRICT;

CREATE TABLE punto_venta_fiscal (
  id                       INTEGER PRIMARY KEY,
  punto_venta_id           INTEGER NOT NULL UNIQUE REFERENCES punto_venta(id),
  sucursal_fiscal_id       INTEGER NOT NULL REFERENCES sucursal_fiscal(id),
  codigo_punto_venta       INTEGER NOT NULL CHECK (codigo_punto_venta >= 0),  -- 0 = sin punto de venta registrado
  codigo_tipo_punto_venta  INTEGER,
  nombre_siat              TEXT,
  estado                   TEXT NOT NULL DEFAULT 'PENDIENTE_REGISTRO'
                           CHECK (estado IN ('PENDIENTE_REGISTRO','REGISTRADO','CERRADO')),
  UNIQUE (sucursal_fiscal_id, codigo_punto_venta),
  CHECK (codigo_punto_venta = 0 OR (codigo_tipo_punto_venta IS NOT NULL AND length(trim(coalesce(nombre_siat,''))) > 0)),
  CHECK (codigo_punto_venta > 0 OR estado = 'REGISTRADO')
) STRICT;

---------------------------------------------------------------- CUIS y CUFD

CREATE TABLE siat_cuis (
  id                    INTEGER PRIMARY KEY,
  punto_venta_fiscal_id INTEGER NOT NULL REFERENCES punto_venta_fiscal(id),
  config_id             INTEGER NOT NULL REFERENCES config_fiscal(id),
  codigo_cuis           TEXT NOT NULL CHECK (length(trim(codigo_cuis)) > 0),
  fecha_vigencia        TEXT NOT NULL CHECK (julianday(fecha_vigencia) IS NOT NULL),
  obtenido_en           TEXT NOT NULL CHECK (julianday(obtenido_en) IS NOT NULL),
  estado                TEXT NOT NULL DEFAULT 'VIGENTE' CHECK (estado IN ('VIGENTE','REEMPLAZADO')),
  UNIQUE (punto_venta_fiscal_id, codigo_cuis)
) STRICT;

CREATE UNIQUE INDEX ux_cuis_vigente ON siat_cuis (punto_venta_fiscal_id) WHERE estado = 'VIGENTE';

-- Un CUFD dura 24 horas. Tras renovar el CUIS hay que obtener un CUFD nuevo.
CREATE TABLE siat_cufd (
  id              INTEGER PRIMARY KEY,
  cuis_id         INTEGER NOT NULL REFERENCES siat_cuis(id),
  codigo_cufd     TEXT NOT NULL UNIQUE CHECK (length(trim(codigo_cufd)) > 0),
  codigo_control  TEXT NOT NULL CHECK (length(trim(codigo_control)) > 0),
  direccion       TEXT NOT NULL,
  obtenido_en     TEXT NOT NULL CHECK (julianday(obtenido_en) IS NOT NULL),
  fecha_vigencia  TEXT NOT NULL CHECK (julianday(fecha_vigencia) IS NOT NULL),
  CHECK (julianday(fecha_vigencia) > julianday(obtenido_en))
) STRICT;

CREATE INDEX ix_cufd_cuis ON siat_cufd (cuis_id, fecha_vigencia);

CREATE TRIGGER tg_cuis_sin_delete BEFORE DELETE ON siat_cuis
BEGIN SELECT RAISE(ABORT, 'Los CUIS no se eliminan'); END;
CREATE TRIGGER tg_cufd_sin_update BEFORE UPDATE ON siat_cufd
BEGIN SELECT RAISE(ABORT, 'Los CUFD no se editan'); END;
CREATE TRIGGER tg_cufd_sin_delete BEFORE DELETE ON siat_cufd
BEGIN SELECT RAISE(ABORT, 'Los CUFD no se eliminan'); END;

---------------------------------------------------------------- Catálogos del SIN y mapeos

-- Se sincronizan a diario por servicio web. codigo_actividad aplica a productos/servicios y leyendas.
CREATE TABLE siat_catalogo (
  id                INTEGER PRIMARY KEY,
  catalogo          TEXT NOT NULL CHECK (catalogo IN
    ('ACTIVIDADES','ACTIVIDADES_DOCUMENTO_SECTOR','LEYENDAS','MENSAJES_SERVICIOS','PRODUCTOS_SERVICIOS',
     'EVENTOS_SIGNIFICATIVOS','MOTIVOS_ANULACION','PAIS_ORIGEN','TIPO_DOCUMENTO_IDENTIDAD',
     'TIPO_DOCUMENTO_SECTOR','TIPO_EMISION','TIPO_HABITACION','TIPO_METODO_PAGO','TIPO_MONEDA',
     'TIPO_PUNTO_VENTA','TIPO_FACTURA','UNIDAD_MEDIDA')),
  codigo            TEXT NOT NULL CHECK (length(trim(codigo)) > 0),
  codigo_actividad  TEXT NOT NULL DEFAULT '',
  descripcion       TEXT NOT NULL,
  sincronizado_en   TEXT NOT NULL,
  UNIQUE (catalogo, codigo, codigo_actividad)
) STRICT;

CREATE TABLE siat_sincronizacion (
  id                    INTEGER PRIMARY KEY,
  catalogo              TEXT NOT NULL,
  punto_venta_fiscal_id INTEGER NOT NULL REFERENCES punto_venta_fiscal(id),
  fecha_hora            TEXT NOT NULL,   -- hora local
  cantidad              INTEGER NOT NULL CHECK (cantidad >= 0),
  estado                TEXT NOT NULL CHECK (estado IN ('OK','ERROR')),
  mensaje               TEXT
) STRICT;

-- Catálogos que usa una factura de Compra y Venta; deben estar sincronizados en las últimas 24 horas.
CREATE VIEW v_siat_catalogo_desactualizado AS
WITH requeridos(catalogo) AS (VALUES
  ('ACTIVIDADES'),('ACTIVIDADES_DOCUMENTO_SECTOR'),('LEYENDAS'),('MENSAJES_SERVICIOS'),('PRODUCTOS_SERVICIOS'),
  ('EVENTOS_SIGNIFICATIVOS'),('MOTIVOS_ANULACION'),('TIPO_DOCUMENTO_IDENTIDAD'),('TIPO_DOCUMENTO_SECTOR'),
  ('TIPO_EMISION'),('TIPO_METODO_PAGO'),('TIPO_MONEDA'),('TIPO_PUNTO_VENTA'),('TIPO_FACTURA'),('UNIDAD_MEDIDA'))
SELECT r.catalogo FROM requeridos r
WHERE NOT EXISTS (SELECT 1 FROM siat_sincronizacion s
                  WHERE s.catalogo = r.catalogo AND s.estado = 'OK'
                    AND julianday(s.fecha_hora) >= julianday(datetime('now', '-4 hours', '-24 hours')));

-- Producto -> códigos del SIN (actividad económica del padrón y código homologado de producto).
CREATE TABLE producto_siat (
  producto_id         INTEGER PRIMARY KEY REFERENCES producto(id),
  codigo_actividad    TEXT NOT NULL CHECK (length(trim(codigo_actividad)) > 0),
  codigo_producto_sin TEXT NOT NULL CHECK (length(trim(codigo_producto_sin)) > 0)
) STRICT;

CREATE TABLE presentacion_siat (
  presentacion_id      INTEGER PRIMARY KEY REFERENCES presentacion(id),
  codigo_unidad_medida TEXT NOT NULL CHECK (length(trim(codigo_unidad_medida)) > 0)
) STRICT;

CREATE TABLE tipo_documento_siat (
  codigo_local  TEXT PRIMARY KEY,       -- el valor de cliente.tipo_documento
  codigo_siat   TEXT NOT NULL CHECK (length(trim(codigo_siat)) > 0)
) STRICT;

-- Código del método de pago cuando se pagan dos medios en una misma venta (medio_a < medio_b).
CREATE TABLE metodo_pago_combinacion (
  medio_a_id   INTEGER NOT NULL REFERENCES medio_pago(id),
  medio_b_id   INTEGER NOT NULL REFERENCES medio_pago(id),
  codigo_siat  TEXT NOT NULL CHECK (length(trim(codigo_siat)) > 0),
  PRIMARY KEY (medio_a_id, medio_b_id),
  CHECK (medio_a_id < medio_b_id)
) STRICT;

CREATE TRIGGER tg_producto_siat_catalogo BEFORE INSERT ON producto_siat
WHEN NOT EXISTS (SELECT 1 FROM siat_catalogo WHERE catalogo = 'PRODUCTOS_SERVICIOS'
                 AND codigo = NEW.codigo_producto_sin AND codigo_actividad = NEW.codigo_actividad)
BEGIN SELECT RAISE(ABORT, 'El producto del SIN no existe en el catálogo sincronizado para esa actividad'); END;

CREATE TRIGGER tg_presentacion_siat_catalogo BEFORE INSERT ON presentacion_siat
WHEN NOT EXISTS (SELECT 1 FROM siat_catalogo WHERE catalogo = 'UNIDAD_MEDIDA' AND codigo = NEW.codigo_unidad_medida)
BEGIN SELECT RAISE(ABORT, 'La unidad de medida no existe en el catálogo sincronizado'); END;

CREATE TRIGGER tg_tipodoc_siat_catalogo BEFORE INSERT ON tipo_documento_siat
WHEN NOT EXISTS (SELECT 1 FROM siat_catalogo WHERE catalogo = 'TIPO_DOCUMENTO_IDENTIDAD' AND codigo = NEW.codigo_siat)
BEGIN SELECT RAISE(ABORT, 'El tipo de documento no existe en el catálogo sincronizado'); END;

CREATE TRIGGER tg_combinacion_catalogo BEFORE INSERT ON metodo_pago_combinacion
WHEN NOT EXISTS (SELECT 1 FROM siat_catalogo WHERE catalogo = 'TIPO_METODO_PAGO' AND codigo = NEW.codigo_siat)
BEGIN SELECT RAISE(ABORT, 'El método de pago no existe en el catálogo sincronizado'); END;

-- medio_pago.codigo_siat (de 003) debe existir en el catálogo.
CREATE TRIGGER tg_medio_pago_catalogo_ins BEFORE INSERT ON medio_pago
WHEN NEW.codigo_siat IS NOT NULL
 AND NOT EXISTS (SELECT 1 FROM siat_catalogo WHERE catalogo = 'TIPO_METODO_PAGO' AND codigo = CAST(NEW.codigo_siat AS TEXT))
BEGIN SELECT RAISE(ABORT, 'El método de pago no existe en el catálogo sincronizado'); END;

CREATE TRIGGER tg_medio_pago_catalogo_upd BEFORE UPDATE OF codigo_siat ON medio_pago
WHEN NEW.codigo_siat IS NOT NULL
 AND NOT EXISTS (SELECT 1 FROM siat_catalogo WHERE catalogo = 'TIPO_METODO_PAGO' AND codigo = CAST(NEW.codigo_siat AS TEXT))
BEGIN SELECT RAISE(ABORT, 'El método de pago no existe en el catálogo sincronizado'); END;

---------------------------------------------------------------- Eventos significativos y contingencia

CREATE TABLE siat_evento (
  id                      INTEGER PRIMARY KEY,
  punto_venta_fiscal_id   INTEGER NOT NULL REFERENCES punto_venta_fiscal(id),
  codigo_evento           TEXT NOT NULL CHECK (length(trim(codigo_evento)) > 0),   -- catálogo EVENTOS_SIGNIFICATIVOS
  descripcion             TEXT NOT NULL CHECK (length(trim(descripcion)) > 0),
  cufd_evento_id          INTEGER NOT NULL REFERENCES siat_cufd(id),  -- CUFD vigente al iniciar
  fecha_inicio            TEXT NOT NULL CHECK (julianday(fecha_inicio) IS NOT NULL),
  fecha_fin               TEXT CHECK (fecha_fin IS NULL OR julianday(fecha_fin) IS NOT NULL),
  estado                  TEXT NOT NULL DEFAULT 'ABIERTO' CHECK (estado IN ('ABIERTO','CERRADO','REGISTRADO','ERROR')),
  codigo_recepcion_evento TEXT,
  CHECK ((estado = 'ABIERTO' AND fecha_fin IS NULL) OR (estado <> 'ABIERTO' AND fecha_fin IS NOT NULL)),
  CHECK (fecha_fin IS NULL OR julianday(fecha_fin) >= julianday(fecha_inicio)),
  CHECK (estado <> 'REGISTRADO' OR length(trim(coalesce(codigo_recepcion_evento,''))) > 0)
) STRICT;

CREATE UNIQUE INDEX ux_evento_abierto ON siat_evento (punto_venta_fiscal_id) WHERE estado = 'ABIERTO';

CREATE TRIGGER tg_evento_catalogo BEFORE INSERT ON siat_evento
WHEN NOT EXISTS (SELECT 1 FROM siat_catalogo WHERE catalogo = 'EVENTOS_SIGNIFICATIVOS' AND codigo = NEW.codigo_evento)
BEGIN SELECT RAISE(ABORT, 'El evento no existe en el catálogo sincronizado'); END;

CREATE TRIGGER tg_evento_update BEFORE UPDATE ON siat_evento
WHEN NEW.id IS NOT OLD.id OR NEW.punto_venta_fiscal_id IS NOT OLD.punto_venta_fiscal_id
  OR NEW.codigo_evento IS NOT OLD.codigo_evento OR NEW.cufd_evento_id IS NOT OLD.cufd_evento_id
  OR NEW.fecha_inicio IS NOT OLD.fecha_inicio OR OLD.estado = 'REGISTRADO'
BEGIN SELECT RAISE(ABORT, 'El evento solo cambia su fin, estado y código de recepción, y no se modifica una vez registrado'); END;

CREATE TRIGGER tg_evento_sin_delete BEFORE DELETE ON siat_evento
BEGIN SELECT RAISE(ABORT, 'Los eventos no se eliminan'); END;

---------------------------------------------------------------- Documentos fiscales

-- Sector 1 = Compra y Venta. 24 = Nota Crédito-Débito. 47 = Nota Crédito-Débito Descuento.
CREATE TABLE documento_fiscal (
  id                              INTEGER PRIMARY KEY,
  codigo_documento_sector         INTEGER NOT NULL CHECK (codigo_documento_sector IN (1,24,47)),
  venta_id                        INTEGER REFERENCES venta(id),
  devolucion_id                   INTEGER REFERENCES devolucion(id),
  documento_origen_id             INTEGER REFERENCES documento_fiscal(id),
  config_id                       INTEGER NOT NULL REFERENCES config_fiscal(id),
  punto_venta_fiscal_id           INTEGER NOT NULL REFERENCES punto_venta_fiscal(id),
  cufd_id                         INTEGER NOT NULL REFERENCES siat_cufd(id),
  numero                          INTEGER NOT NULL CHECK (numero > 0),
  tipo_emision                    INTEGER NOT NULL CHECK (tipo_emision IN (1,2,3)),   -- 1 en línea, 2 fuera de línea, 3 masiva
  tipo_factura                    INTEGER NOT NULL CHECK (tipo_factura IN (1,2,3)),   -- 1 con derecho a crédito fiscal
  fecha_emision                   TEXT NOT NULL CHECK (julianday(fecha_emision) IS NOT NULL),
  cuf                             TEXT NOT NULL UNIQUE CHECK (length(trim(cuf)) > 0),
  codigo_tipo_documento_identidad TEXT NOT NULL,
  numero_documento                TEXT NOT NULL CHECK (length(trim(numero_documento)) > 0),
  complemento                     TEXT,
  nombre_razon_social             TEXT,
  codigo_cliente                  TEXT NOT NULL CHECK (length(trim(codigo_cliente)) > 0),
  codigo_excepcion                INTEGER NOT NULL DEFAULT 0 CHECK (codigo_excepcion IN (0,1)),
  codigo_metodo_pago              TEXT,
  numero_tarjeta_ofuscado         TEXT CHECK (numero_tarjeta_ofuscado IS NULL
                                    OR numero_tarjeta_ofuscado GLOB '[0-9][0-9][0-9][0-9]00000000[0-9][0-9][0-9][0-9]'),
  monto_total_centavos            INTEGER NOT NULL CHECK (monto_total_centavos >= 0),
  monto_total_sujeto_iva_centavos INTEGER NOT NULL CHECK (monto_total_sujeto_iva_centavos >= 0),
  monto_gift_card_centavos        INTEGER NOT NULL DEFAULT 0 CHECK (monto_gift_card_centavos = 0),  -- no se usa
  descuento_adicional_centavos    INTEGER NOT NULL DEFAULT 0 CHECK (descuento_adicional_centavos >= 0),
  codigo_moneda                   TEXT NOT NULL,
  tipo_cambio_diezmilesimas       INTEGER NOT NULL DEFAULT 10000 CHECK (tipo_cambio_diezmilesimas = 10000),  -- solo bolivianos
  monto_total_moneda_centavos     INTEGER NOT NULL CHECK (monto_total_moneda_centavos = monto_total_centavos),
  leyenda                         TEXT NOT NULL CHECK (length(trim(leyenda)) > 0),
  usuario                         TEXT NOT NULL CHECK (length(trim(usuario)) > 0),
  cafc                            TEXT,
  evento_id                       INTEGER REFERENCES siat_evento(id),
  estado                          TEXT NOT NULL DEFAULT 'GENERADA'
                                  CHECK (estado IN ('GENERADA','PENDIENTE','OBSERVADA','VALIDADA','ANULADA')),
  codigo_estado_siat              INTEGER,   -- 901 pendiente, 904 observado, 908 validado
  codigo_recepcion                TEXT,
  respuesta                       TEXT,
  creado_en                       TEXT NOT NULL DEFAULT (datetime('now')),
  CHECK (tipo_emision <> 2 OR evento_id IS NOT NULL),
  CHECK (cafc IS NULL OR tipo_emision = 2),
  CHECK (codigo_documento_sector <> 1 OR (venta_id IS NOT NULL AND codigo_metodo_pago IS NOT NULL AND documento_origen_id IS NULL)),
  CHECK (codigo_documento_sector = 1 OR (devolucion_id IS NOT NULL AND documento_origen_id IS NOT NULL)),
  CHECK (estado <> 'VALIDADA' OR codigo_estado_siat = 908),
  CHECK (estado <> 'OBSERVADA' OR codigo_estado_siat = 904)
) STRICT;

CREATE UNIQUE INDEX ux_doc_numero ON documento_fiscal (punto_venta_fiscal_id, codigo_documento_sector, numero);
-- Una venta tiene una sola factura activa; una observada permite emitir otra.
CREATE UNIQUE INDEX ux_doc_factura_activa ON documento_fiscal (venta_id)
  WHERE codigo_documento_sector = 1 AND estado IN ('GENERADA','PENDIENTE','VALIDADA');
CREATE INDEX ix_doc_estado ON documento_fiscal (estado);

CREATE TABLE documento_fiscal_detalle (
  id                         INTEGER PRIMARY KEY,
  documento_id               INTEGER NOT NULL REFERENCES documento_fiscal(id),
  linea                      INTEGER NOT NULL CHECK (linea > 0),
  venta_detalle_id           INTEGER REFERENCES venta_detalle(id),
  actividad_economica        TEXT NOT NULL CHECK (length(trim(actividad_economica)) > 0),
  codigo_producto_sin        TEXT NOT NULL CHECK (length(trim(codigo_producto_sin)) > 0),
  codigo_producto            TEXT NOT NULL CHECK (length(trim(codigo_producto)) > 0),
  descripcion                TEXT NOT NULL CHECK (length(trim(descripcion)) > 0),
  cantidad                   INTEGER NOT NULL CHECK (cantidad >= 1),
  unidad_medida              TEXT NOT NULL CHECK (length(trim(unidad_medida)) > 0),
  precio_unitario_centavos   INTEGER NOT NULL CHECK (precio_unitario_centavos > 0),
  monto_descuento_centavos   INTEGER NOT NULL DEFAULT 0 CHECK (monto_descuento_centavos >= 0),
  subtotal_centavos          INTEGER NOT NULL CHECK (subtotal_centavos >= 0),
  codigo_detalle_transaccion INTEGER CHECK (codigo_detalle_transaccion IN (1,2)),  -- notas: 1 original, 2 devuelto
  nro_item                   INTEGER,                                               -- nota con descuento
  UNIQUE (documento_id, linea),
  CHECK (subtotal_centavos = cantidad * precio_unitario_centavos - monto_descuento_centavos)
) STRICT;

CREATE TABLE documento_fiscal_xml (
  documento_id  INTEGER PRIMARY KEY REFERENCES documento_fiscal(id),
  xml           TEXT NOT NULL CHECK (length(xml) > 0),
  hash_sha256   TEXT NOT NULL CHECK (length(hash_sha256) = 64)
) STRICT;

CREATE TABLE nota_credito_debito (
  documento_id                          INTEGER PRIMARY KEY REFERENCES documento_fiscal(id),
  numero_nota                           INTEGER NOT NULL CHECK (numero_nota > 0),
  numero_factura_origen                 INTEGER NOT NULL,
  cuf_origen                            TEXT NOT NULL,
  fecha_emision_origen                  TEXT NOT NULL,
  monto_total_original_centavos         INTEGER NOT NULL CHECK (monto_total_original_centavos > 0),
  monto_total_devuelto_centavos         INTEGER NOT NULL CHECK (monto_total_devuelto_centavos > 0),
  monto_descuento_credito_debito_centavos INTEGER NOT NULL CHECK (monto_descuento_credito_debito_centavos >= 0),
  monto_efectivo_credito_debito_centavos INTEGER NOT NULL CHECK (monto_efectivo_credito_debito_centavos >= 0),
  CHECK (monto_total_devuelto_centavos <= monto_total_original_centavos)
) STRICT;

-- Venta registrada sin factura (solo en modo SIN_FACTURA).
CREATE TABLE venta_sin_factura (
  venta_id   INTEGER PRIMARY KEY REFERENCES venta(id),
  config_id  INTEGER NOT NULL REFERENCES config_fiscal(id),
  motivo     TEXT NOT NULL CHECK (length(trim(motivo)) > 0)
) STRICT;

-- ---------- Triggers de documento_fiscal

-- Configuración en modo FISCAL, CUFD de este punto de venta y vigente al emitir (con la extensión de contingencia).
CREATE TRIGGER tg_doc_cufd BEFORE INSERT ON documento_fiscal
WHEN NOT EXISTS (
  SELECT 1 FROM config_fiscal cf, siat_cufd c JOIN siat_cuis s ON s.id = c.cuis_id
  WHERE cf.id = NEW.config_id AND cf.modo_facturacion = 'FISCAL'
    AND c.id = NEW.cufd_id AND s.punto_venta_fiscal_id = NEW.punto_venta_fiscal_id
    AND julianday(NEW.fecha_emision) >= julianday(c.obtenido_en)
    AND julianday(NEW.fecha_emision) <= julianday(c.fecha_vigencia)
        + CASE WHEN NEW.tipo_emision = 2 THEN cf.horas_extension_cufd / 24.0 ELSE 0 END)
BEGIN SELECT RAISE(ABORT, 'Configuración no fiscal o CUFD ajeno, aún no vigente o vencido para la fecha de emisión'); END;

CREATE TRIGGER tg_doc_venta BEFORE INSERT ON documento_fiscal
WHEN NEW.codigo_documento_sector = 1 AND NOT EXISTS (SELECT 1 FROM venta WHERE id = NEW.venta_id AND estado = 'COMPLETADA')
BEGIN SELECT RAISE(ABORT, 'La factura corresponde a una venta completada'); END;

CREATE TRIGGER tg_doc_nota BEFORE INSERT ON documento_fiscal
WHEN NEW.codigo_documento_sector <> 1 AND NOT EXISTS (
  SELECT 1 FROM documento_fiscal o JOIN devolucion d ON d.id = NEW.devolucion_id
  WHERE o.id = NEW.documento_origen_id AND o.codigo_documento_sector = 1 AND o.estado = 'VALIDADA'
    AND d.venta_id = o.venta_id)
BEGIN SELECT RAISE(ABORT, 'La nota se emite sobre una factura validada de la misma venta que la devolución'); END;

CREATE TRIGGER tg_doc_update BEFORE UPDATE ON documento_fiscal
WHEN NEW.id IS NOT OLD.id OR NEW.codigo_documento_sector IS NOT OLD.codigo_documento_sector
  OR NEW.venta_id IS NOT OLD.venta_id OR NEW.devolucion_id IS NOT OLD.devolucion_id
  OR NEW.documento_origen_id IS NOT OLD.documento_origen_id OR NEW.config_id IS NOT OLD.config_id
  OR NEW.punto_venta_fiscal_id IS NOT OLD.punto_venta_fiscal_id OR NEW.cufd_id IS NOT OLD.cufd_id
  OR NEW.numero IS NOT OLD.numero OR NEW.tipo_emision IS NOT OLD.tipo_emision OR NEW.fecha_emision IS NOT OLD.fecha_emision
  OR NEW.cuf IS NOT OLD.cuf OR NEW.numero_documento IS NOT OLD.numero_documento
  OR NEW.nombre_razon_social IS NOT OLD.nombre_razon_social OR NEW.codigo_metodo_pago IS NOT OLD.codigo_metodo_pago
  OR NEW.monto_total_centavos IS NOT OLD.monto_total_centavos
  OR NEW.monto_total_sujeto_iva_centavos IS NOT OLD.monto_total_sujeto_iva_centavos
  OR NEW.descuento_adicional_centavos IS NOT OLD.descuento_adicional_centavos
  OR NEW.leyenda IS NOT OLD.leyenda OR NEW.evento_id IS NOT OLD.evento_id OR NEW.cafc IS NOT OLD.cafc
BEGIN SELECT RAISE(ABORT, 'Un documento fiscal solo cambia de estado y de respuesta'); END;

-- GENERADA -> PENDIENTE | VALIDADA | OBSERVADA; PENDIENTE -> VALIDADA | OBSERVADA;
-- VALIDADA -> ANULADA (con anulación confirmada); ANULADA -> VALIDADA (con reversión confirmada).
CREATE TRIGGER tg_doc_transicion BEFORE UPDATE OF estado ON documento_fiscal
WHEN NEW.estado <> OLD.estado AND NOT (
     (OLD.estado = 'GENERADA' AND NEW.estado IN ('PENDIENTE','VALIDADA','OBSERVADA'))
  OR (OLD.estado = 'PENDIENTE' AND NEW.estado IN ('VALIDADA','OBSERVADA'))
  OR (OLD.estado = 'VALIDADA' AND NEW.estado = 'ANULADA'
      AND EXISTS (SELECT 1 FROM siat_anulacion a WHERE a.documento_id = OLD.id AND a.estado = 'CONFIRMADA'))
  OR (OLD.estado = 'ANULADA' AND NEW.estado = 'VALIDADA'
      AND EXISTS (SELECT 1 FROM siat_reversion r JOIN siat_anulacion a ON a.id = r.anulacion_id
                  WHERE a.documento_id = OLD.id AND r.estado = 'CONFIRMADA')))
BEGIN SELECT RAISE(ABORT, 'Cambio de estado no permitido para el documento fiscal'); END;

CREATE TRIGGER tg_doc_sin_delete BEFORE DELETE ON documento_fiscal
BEGIN SELECT RAISE(ABORT, 'Los documentos fiscales no se eliminan'); END;

-- El detalle y el XML solo se cargan mientras el documento está GENERADA, y luego no cambian.
CREATE TRIGGER tg_docdet_generada BEFORE INSERT ON documento_fiscal_detalle
WHEN NOT EXISTS (SELECT 1 FROM documento_fiscal WHERE id = NEW.documento_id AND estado = 'GENERADA')
BEGIN SELECT RAISE(ABORT, 'El detalle se carga solo mientras el documento está GENERADA'); END;
CREATE TRIGGER tg_docdet_sin_update BEFORE UPDATE ON documento_fiscal_detalle
BEGIN SELECT RAISE(ABORT, 'El detalle fiscal no se edita'); END;
CREATE TRIGGER tg_docdet_sin_delete BEFORE DELETE ON documento_fiscal_detalle
BEGIN SELECT RAISE(ABORT, 'El detalle fiscal no se elimina'); END;
CREATE TRIGGER tg_docxml_generada BEFORE INSERT ON documento_fiscal_xml
WHEN NOT EXISTS (SELECT 1 FROM documento_fiscal WHERE id = NEW.documento_id AND estado = 'GENERADA')
BEGIN SELECT RAISE(ABORT, 'El XML se carga solo mientras el documento está GENERADO'); END;
CREATE TRIGGER tg_docxml_sin_update BEFORE UPDATE ON documento_fiscal_xml
BEGIN SELECT RAISE(ABORT, 'El XML no se edita'); END;
CREATE TRIGGER tg_docxml_sin_delete BEFORE DELETE ON documento_fiscal_xml
BEGIN SELECT RAISE(ABORT, 'El XML no se elimina'); END;

-- La nota calcula el efectivo con la tasa configurada (13 % del monto devuelto, HALF-UP).
CREATE TRIGGER tg_nota_valida BEFORE INSERT ON nota_credito_debito
WHEN NOT EXISTS (
  SELECT 1 FROM documento_fiscal d JOIN config_fiscal cf ON cf.id = d.config_id
  WHERE d.id = NEW.documento_id AND d.codigo_documento_sector IN (24,47)
    AND NEW.monto_efectivo_credito_debito_centavos
        = (NEW.monto_total_devuelto_centavos * cf.tasa_credito_debito_pb + 5000) / 10000)
BEGIN SELECT RAISE(ABORT, 'La nota no corresponde a una nota fiscal o el efectivo no es la tasa del monto devuelto'); END;

CREATE TRIGGER tg_nota_sin_update BEFORE UPDATE ON nota_credito_debito
BEGIN SELECT RAISE(ABORT, 'Las notas no se editan'); END;

CREATE TRIGGER tg_sinfactura_modo BEFORE INSERT ON venta_sin_factura
WHEN NOT EXISTS (SELECT 1 FROM config_fiscal WHERE id = NEW.config_id AND modo_facturacion = 'SIN_FACTURA')
BEGIN SELECT RAISE(ABORT, 'Solo se registra una venta sin factura con la configuración en modo SIN_FACTURA'); END;
CREATE TRIGGER tg_sinfactura_sin_update BEFORE UPDATE ON venta_sin_factura
BEGIN SELECT RAISE(ABORT, 'No se edita'); END;
CREATE TRIGGER tg_sinfactura_sin_delete BEFORE DELETE ON venta_sin_factura
BEGIN SELECT RAISE(ABORT, 'No se elimina'); END;

---------------------------------------------------------------- Anulación y reversión

CREATE TABLE siat_anulacion (
  id                INTEGER PRIMARY KEY,
  documento_id      INTEGER NOT NULL REFERENCES documento_fiscal(id),
  codigo_motivo     TEXT NOT NULL,
  solicitada_en     TEXT NOT NULL CHECK (julianday(solicitada_en) IS NOT NULL),
  usuario_id        INTEGER NOT NULL REFERENCES usuario(id),
  estado            TEXT NOT NULL DEFAULT 'SOLICITADA' CHECK (estado IN ('SOLICITADA','CONFIRMADA','RECHAZADA')),
  codigo_recepcion  TEXT,
  respuesta         TEXT
) STRICT;

CREATE UNIQUE INDEX ux_anulacion_vigente ON siat_anulacion (documento_id) WHERE estado IN ('SOLICITADA','CONFIRMADA');

CREATE TABLE siat_reversion (
  id                INTEGER PRIMARY KEY,
  anulacion_id      INTEGER NOT NULL UNIQUE REFERENCES siat_anulacion(id),   -- una sola vez por anulación
  solicitada_en     TEXT NOT NULL CHECK (julianday(solicitada_en) IS NOT NULL),
  usuario_id        INTEGER NOT NULL REFERENCES usuario(id),
  estado            TEXT NOT NULL DEFAULT 'SOLICITADA' CHECK (estado IN ('SOLICITADA','CONFIRMADA','RECHAZADA')),
  codigo_recepcion  TEXT,
  respuesta         TEXT
) STRICT;

-- La anulación y su reversión se piden hasta el día 9 del mes siguiente a la emisión (página de anulación del SIAT).
CREATE TRIGGER tg_anulacion_valida BEFORE INSERT ON siat_anulacion
WHEN NOT EXISTS (
       SELECT 1 FROM documento_fiscal d
       WHERE d.id = NEW.documento_id AND d.estado = 'VALIDADA'
         AND date(NEW.solicitada_en) <= date(substr(d.fecha_emision, 1, 7) || '-01', '+1 month', '+8 days'))
  OR NOT EXISTS (SELECT 1 FROM siat_catalogo WHERE catalogo = 'MOTIVOS_ANULACION' AND codigo = NEW.codigo_motivo)
  OR EXISTS (SELECT 1 FROM siat_reversion r JOIN siat_anulacion a ON a.id = r.anulacion_id
             WHERE a.documento_id = NEW.documento_id AND r.estado IN ('SOLICITADA','CONFIRMADA'))
BEGIN SELECT RAISE(ABORT, 'No se puede anular: documento no validado, fuera del plazo (día 9 del mes siguiente), motivo inexistente o ya revertido'); END;

CREATE TRIGGER tg_reversion_valida BEFORE INSERT ON siat_reversion
WHEN NOT EXISTS (
  SELECT 1 FROM siat_anulacion a JOIN documento_fiscal d ON d.id = a.documento_id
  WHERE a.id = NEW.anulacion_id AND a.estado = 'CONFIRMADA' AND d.estado = 'ANULADA'
    AND date(NEW.solicitada_en) <= date(substr(d.fecha_emision, 1, 7) || '-01', '+1 month', '+8 days'))
BEGIN SELECT RAISE(ABORT, 'No se puede revertir: la anulación no está confirmada o venció el plazo'); END;

CREATE TRIGGER tg_anulacion_sin_delete BEFORE DELETE ON siat_anulacion
BEGIN SELECT RAISE(ABORT, 'Las anulaciones no se eliminan'); END;
CREATE TRIGGER tg_reversion_sin_delete BEFORE DELETE ON siat_reversion
BEGIN SELECT RAISE(ABORT, 'Las reversiones no se eliminan'); END;

---------------------------------------------------------------- Paquetes y outbox

-- Facturas emitidas fuera de línea se envían en paquetes de hasta 500.
CREATE TABLE siat_paquete (
  id                  INTEGER PRIMARY KEY,
  evento_id           INTEGER NOT NULL REFERENCES siat_evento(id),
  cantidad            INTEGER NOT NULL CHECK (cantidad BETWEEN 1 AND 500),
  hash_sha256         TEXT NOT NULL CHECK (length(hash_sha256) = 64),
  cafc                TEXT,
  codigo_recepcion    TEXT,
  codigo_estado_siat  INTEGER,
  estado              TEXT NOT NULL DEFAULT 'ARMADO' CHECK (estado IN ('ARMADO','ENVIADO','VALIDADO','OBSERVADO')),
  creado_en           TEXT NOT NULL DEFAULT (datetime('now'))
) STRICT;

CREATE TABLE siat_paquete_documento (
  paquete_id    INTEGER NOT NULL REFERENCES siat_paquete(id),
  documento_id  INTEGER NOT NULL UNIQUE REFERENCES documento_fiscal(id),
  PRIMARY KEY (paquete_id, documento_id)
) STRICT;

CREATE TRIGGER tg_paquete_documento BEFORE INSERT ON siat_paquete_documento
WHEN NOT EXISTS (SELECT 1 FROM siat_paquete p JOIN documento_fiscal d ON d.evento_id = p.evento_id
                 WHERE p.id = NEW.paquete_id AND d.id = NEW.documento_id AND d.tipo_emision = 2)
  OR (SELECT count(*) FROM siat_paquete_documento WHERE paquete_id = NEW.paquete_id) >= 500
BEGIN SELECT RAISE(ABORT, 'El documento no es de la contingencia del paquete, no es fuera de línea, o el paquete ya tiene 500'); END;

CREATE TRIGGER tg_paquete_doc_sin_update BEFORE UPDATE ON siat_paquete_documento
BEGIN SELECT RAISE(ABORT, 'No se edita'); END;
CREATE TRIGGER tg_paquete_doc_sin_delete BEFORE DELETE ON siat_paquete_documento
BEGIN SELECT RAISE(ABORT, 'No se elimina'); END;

-- Cola de envíos al SIN, con reintentos. Se procesa fuera de la transacción de venta.
CREATE TABLE siat_envio (
  id                INTEGER PRIMARY KEY,
  tipo              TEXT NOT NULL CHECK (tipo IN
                      ('RECEPCION_FACTURA','RECEPCION_PAQUETE','VALIDACION_PAQUETE','ANULACION','REVERSION',
                       'REGISTRO_EVENTO','VERIFICACION_ESTADO')),
  documento_id      INTEGER REFERENCES documento_fiscal(id),
  paquete_id        INTEGER REFERENCES siat_paquete(id),
  evento_id         INTEGER REFERENCES siat_evento(id),
  anulacion_id      INTEGER REFERENCES siat_anulacion(id),
  estado            TEXT NOT NULL DEFAULT 'PENDIENTE' CHECK (estado IN ('PENDIENTE','ENVIADO','ERROR')),
  intentos          INTEGER NOT NULL DEFAULT 0 CHECK (intentos >= 0),
  proximo_intento   TEXT,
  ultimo_error      TEXT,
  creado_en         TEXT NOT NULL DEFAULT (datetime('now')),
  CHECK ((documento_id IS NOT NULL) + (paquete_id IS NOT NULL) + (evento_id IS NOT NULL) + (anulacion_id IS NOT NULL) = 1)
) STRICT;

CREATE UNIQUE INDEX ux_envio_pendiente_doc ON siat_envio (documento_id, tipo) WHERE estado = 'PENDIENTE' AND documento_id IS NOT NULL;
CREATE UNIQUE INDEX ux_envio_pendiente_paq ON siat_envio (paquete_id, tipo) WHERE estado = 'PENDIENTE' AND paquete_id IS NOT NULL;
CREATE UNIQUE INDEX ux_envio_pendiente_evt ON siat_envio (evento_id, tipo) WHERE estado = 'PENDIENTE' AND evento_id IS NOT NULL;
CREATE UNIQUE INDEX ux_envio_pendiente_anu ON siat_envio (anulacion_id, tipo) WHERE estado = 'PENDIENTE' AND anulacion_id IS NOT NULL;

---------------------------------------------------------------- Vistas de control

-- Inconsistencias fiscales de una venta. Los montos de la factura deben salir de la venta:
--   montoDescuento de cada línea  = descuento de la línea (promociones y descuentos manuales)
--   descuentoAdicional            = canje de puntos
--   montoTotal                    = suma de subTotal - descuentoAdicional   (por validar en el ambiente de pruebas)
--   montoTotalSujetoIva           = montoTotal - montoGiftCard              (por validar en el ambiente de pruebas)
CREATE VIEW v_venta_descuadre_fiscal AS
WITH cfg AS (
  SELECT v.id AS venta_id,
         (SELECT c.modo_facturacion FROM config_fiscal c WHERE c.vigente_desde <= v.fecha_hora
          ORDER BY c.vigente_desde DESC LIMIT 1) AS modo
  FROM venta v),
fac AS (
  SELECT d.* FROM documento_fiscal d
  WHERE d.codigo_documento_sector = 1 AND d.estado IN ('GENERADA','PENDIENTE','VALIDADA'))
SELECT venta_id, 'SIN_CONFIGURACION_FISCAL' AS problema, NULL AS detalle_id FROM cfg WHERE modo IS NULL
UNION ALL
SELECT c.venta_id, 'MODO_FISCAL_SIN_FACTURA', NULL FROM cfg c
WHERE c.modo = 'FISCAL' AND NOT EXISTS (SELECT 1 FROM fac WHERE fac.venta_id = c.venta_id)
UNION ALL
SELECT c.venta_id, 'MODO_SIN_FACTURA_SIN_REGISTRO', NULL FROM cfg c
WHERE c.modo = 'SIN_FACTURA' AND NOT EXISTS (SELECT 1 FROM venta_sin_factura s WHERE s.venta_id = c.venta_id)
UNION ALL
SELECT s.venta_id, 'SIN_FACTURA_EN_MODO_FISCAL', NULL FROM venta_sin_factura s JOIN cfg c ON c.venta_id = s.venta_id
WHERE c.modo = 'FISCAL'
UNION ALL
SELECT f.venta_id, 'FACTURA_TOTAL_NO_COINCIDE', NULL FROM fac f JOIN venta v ON v.id = f.venta_id
WHERE f.monto_total_centavos <> v.total_centavos
UNION ALL
SELECT f.venta_id, 'FACTURA_DESCUENTO_ADICIONAL_NO_COINCIDE', NULL FROM fac f JOIN venta v ON v.id = f.venta_id
WHERE f.descuento_adicional_centavos <> v.descuento_adicional_centavos
UNION ALL
SELECT f.venta_id, 'FACTURA_SUBTOTALES_NO_COINCIDEN', NULL FROM fac f JOIN venta v ON v.id = f.venta_id
WHERE coalesce((SELECT sum(subtotal_centavos) FROM documento_fiscal_detalle WHERE documento_id = f.id), 0)
   <> v.bruto_centavos - v.descuento_lineas_centavos
UNION ALL
SELECT f.venta_id, 'FACTURA_TOTAL_NO_CUADRA', NULL FROM fac f
WHERE f.monto_total_centavos <> coalesce((SELECT sum(subtotal_centavos) FROM documento_fiscal_detalle WHERE documento_id = f.id), 0)
                                  - f.descuento_adicional_centavos
UNION ALL
SELECT f.venta_id, 'FACTURA_SUJETO_IVA_NO_CUADRA', NULL FROM fac f
WHERE f.monto_total_sujeto_iva_centavos <> f.monto_total_centavos - f.monto_gift_card_centavos
UNION ALL
SELECT f.venta_id, 'FACTURA_LINEA_NO_COINCIDE', d.id
FROM fac f JOIN venta_detalle d ON d.venta_id = f.venta_id
LEFT JOIN documento_fiscal_detalle x ON x.documento_id = f.id AND x.venta_detalle_id = d.id
WHERE x.id IS NULL OR x.cantidad <> d.cantidad OR x.precio_unitario_centavos <> d.precio_unitario_centavos
   OR x.monto_descuento_centavos <> d.descuento_centavos OR x.codigo_producto <> (SELECT codigo_interno FROM producto WHERE id = d.producto_id)
UNION ALL
SELECT f.venta_id, 'FACTURA_CODIGOS_SIN_NO_COINCIDEN', d.id
FROM fac f JOIN venta_detalle d ON d.venta_id = f.venta_id
JOIN documento_fiscal_detalle x ON x.documento_id = f.id AND x.venta_detalle_id = d.id
LEFT JOIN producto_siat ps ON ps.producto_id = d.producto_id
LEFT JOIN presentacion_siat us ON us.presentacion_id = d.presentacion_id
WHERE ps.producto_id IS NULL OR us.presentacion_id IS NULL
   OR x.codigo_producto_sin <> ps.codigo_producto_sin OR x.actividad_economica <> ps.codigo_actividad
   OR x.unidad_medida <> us.codigo_unidad_medida
UNION ALL
SELECT f.venta_id, 'FACTURA_METODO_PAGO_NO_COINCIDE', NULL
FROM fac f
WHERE (SELECT count(DISTINCT medio_pago_id) FROM pago WHERE venta_id = f.venta_id) = 1
  AND f.codigo_metodo_pago <> (SELECT CAST(m.codigo_siat AS TEXT) FROM pago p JOIN medio_pago m ON m.id = p.medio_pago_id
                               WHERE p.venta_id = f.venta_id LIMIT 1)
UNION ALL
SELECT f.venta_id, 'METODO_PAGO_MIXTO_SIN_REGLA', NULL
FROM fac f
WHERE (SELECT count(DISTINCT medio_pago_id) FROM pago WHERE venta_id = f.venta_id) > 1
  AND NOT EXISTS (
    SELECT 1 FROM metodo_pago_combinacion c
    WHERE c.codigo_siat = f.codigo_metodo_pago
      AND (SELECT count(DISTINCT medio_pago_id) FROM pago WHERE venta_id = f.venta_id) = 2
      AND EXISTS (SELECT 1 FROM pago WHERE venta_id = f.venta_id AND medio_pago_id = c.medio_a_id)
      AND EXISTS (SELECT 1 FROM pago WHERE venta_id = f.venta_id AND medio_pago_id = c.medio_b_id));

-- Vista que consulta la aplicación: 003 + 004 + fiscal.
DROP VIEW v_venta_descuadre;
CREATE VIEW v_venta_descuadre AS
SELECT venta_id, problema, detalle_id FROM v_venta_descuadre_base
UNION ALL
SELECT venta_id, problema, detalle_id FROM v_venta_descuadre_recetas
UNION ALL
SELECT venta_id, problema, detalle_id FROM v_venta_descuadre_fiscal;

-- Lista de preparación del punto de venta para facturar. Debe estar vacía antes de vender en modo FISCAL.
CREATE VIEW v_fiscal_preparacion AS
SELECT NULL AS punto_venta_fiscal_id, 'SIN_CONFIGURACION_FISCAL' AS problema, 1 AS cantidad
WHERE NOT EXISTS (SELECT 1 FROM v_config_fiscal_vigente)
UNION ALL
SELECT p.id, 'PUNTO_DE_VENTA_NO_REGISTRADO', 1 FROM punto_venta_fiscal p WHERE p.estado <> 'REGISTRADO'
UNION ALL
SELECT p.id, 'SIN_CUIS_VIGENTE', 1 FROM punto_venta_fiscal p
WHERE NOT EXISTS (SELECT 1 FROM siat_cuis c WHERE c.punto_venta_fiscal_id = p.id AND c.estado = 'VIGENTE'
                  AND julianday(c.fecha_vigencia) > julianday(datetime('now', '-4 hours')))
UNION ALL
SELECT p.id, 'SIN_CUFD_VIGENTE', 1 FROM punto_venta_fiscal p
WHERE NOT EXISTS (SELECT 1 FROM siat_cufd d JOIN siat_cuis c ON c.id = d.cuis_id
                  WHERE c.punto_venta_fiscal_id = p.id AND c.estado = 'VIGENTE'
                    AND julianday(d.obtenido_en) <= julianday(datetime('now', '-4 hours'))
                    AND julianday(d.fecha_vigencia) > julianday(datetime('now', '-4 hours')))
UNION ALL
SELECT NULL, 'CATALOGO_DESACTUALIZADO:' || catalogo, 1 FROM v_siat_catalogo_desactualizado
UNION ALL
SELECT NULL, 'PRODUCTOS_ACTIVOS_SIN_CODIGO_SIN', count(*) FROM producto p
WHERE p.activo = 1 AND NOT EXISTS (SELECT 1 FROM producto_siat s WHERE s.producto_id = p.id)
HAVING count(*) > 0
UNION ALL
SELECT NULL, 'PRESENTACIONES_VENDIBLES_SIN_UNIDAD', count(*) FROM presentacion p
WHERE p.activo = 1 AND p.se_vende = 1 AND NOT EXISTS (SELECT 1 FROM presentacion_siat s WHERE s.presentacion_id = p.id)
HAVING count(*) > 0
UNION ALL
SELECT NULL, 'MEDIOS_DE_PAGO_SIN_CODIGO_SIAT', count(*) FROM medio_pago WHERE activo = 1 AND codigo_siat IS NULL
HAVING count(*) > 0;

-- Plazos y vencimientos. La hora local es UTC-4. Los plazos salen de la configuración vigente.
CREATE VIEW v_siat_alertas AS
WITH ahora(t) AS (SELECT datetime('now', '-4 hours')),
     cfg AS (SELECT * FROM v_config_fiscal_vigente)
SELECT 'EVENTO_SIN_REGISTRAR_FUERA_DE_PLAZO' AS alerta, e.id AS referencia_id
FROM siat_evento e, cfg, ahora
WHERE e.estado = 'CERRADO' AND julianday(ahora.t) > julianday(e.fecha_fin) + cfg.horas_registro_evento / 24.0
UNION ALL
SELECT 'FACTURAS_OFFLINE_SIN_ENVIAR_FUERA_DE_PLAZO', d.id
FROM documento_fiscal d JOIN siat_evento e ON e.id = d.evento_id, cfg, ahora
WHERE d.tipo_emision = 2 AND d.estado IN ('GENERADA','PENDIENTE') AND e.fecha_fin IS NOT NULL
  AND julianday(ahora.t) > julianday(e.fecha_fin) + cfg.horas_envio_offline / 24.0
UNION ALL
SELECT 'EVENTO_ABIERTO_SUPERA_LA_EXTENSION_DEL_CUFD', e.id
FROM siat_evento e, cfg, ahora
WHERE e.estado = 'ABIERTO' AND julianday(ahora.t) > julianday(e.fecha_inicio) + cfg.horas_extension_cufd / 24.0
UNION ALL
SELECT 'CUIS_POR_VENCER', c.id
FROM siat_cuis c, cfg, ahora
WHERE c.estado = 'VIGENTE' AND julianday(c.fecha_vigencia) <= julianday(ahora.t) + cfg.dias_alerta_cuis;

-- Un paquete debe declarar la cantidad real de documentos que contiene.
CREATE VIEW v_siat_paquete_descuadre AS
SELECT p.id AS paquete_id, 'CANTIDAD_NO_COINCIDE' AS problema FROM siat_paquete p
WHERE p.cantidad <> (SELECT count(*) FROM siat_paquete_documento WHERE paquete_id = p.id);
