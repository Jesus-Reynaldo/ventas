"""Pruebas del esquema 005 (facturación SIAT). Los códigos del SIN que se usan aquí (actividad, producto,
unidad de medida, métodos de pago, motivos, eventos) son valores de prueba, no los del catálogo real."""
import sqlite3, sys, os

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cuf import generar_cuf, modulo11

db = sqlite3.connect(":memory:", isolation_level=None)
db.execute("PRAGMA foreign_keys = ON")
db.execute("PRAGMA recursive_triggers = ON")
for ruta in sys.argv[1:]:
    db.executescript(open(ruta, encoding="utf-8").read())

FECHA = "2026-12-01 15:00:00"          # UTC; 11:00 hora local
EMISION = "2026-12-01T11:00:00.000"
fallos = 0

def check(nombre, ok):
    global fallos
    fallos += not ok
    print(("OK   " if ok else "FALLA"), nombre)

def problemas(vid):
    return sorted({r[0] for r in db.execute("SELECT problema FROM v_venta_descuadre WHERE venta_id=?", (vid,))})

def escenario(nombre, fn, error=None, problemas_esperados=None):
    db.execute("SAVEPOINT t")
    try:
        try:
            r = fn()
            if error:
                check(f"{nombre} (debía rechazarse)", False)
            elif problemas_esperados is not None:
                check(f"{nombre} -> {problemas(r)}", problemas(r) == sorted(problemas_esperados))
            else:
                check(nombre, True)
        except sqlite3.DatabaseError as e:
            check(f"{nombre} -> {str(e)[:105]}", bool(error) and error.lower() in str(e).lower())
    finally:
        db.execute("ROLLBACK TO t"); db.execute("RELEASE t")

print("--- sin configuración")
prep0 = {r[1] for r in db.execute("SELECT * FROM v_fiscal_preparacion")}
check(f"preparación indica falta de configuración: {sorted(prep0)[:3]}...", "SIN_CONFIGURACION_FISCAL" in prep0)

db.executescript("""
INSERT INTO usuario(id,nombre,rol) VALUES (1,'cajero','CAJERO'),(2,'supervisor','SUPERVISOR');
INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,categoria_control_id,unidad_base) VALUES
 (1,'P1','MEDICAMENTO','Libre uno',1,'tableta'),(7,'P7','MEDICAMENTO','Libre siete',1,'tableta');
INSERT INTO presentacion(id,producto_id,nombre,factor) VALUES (1,1,'U',1),(7,7,'U',1);
INSERT INTO precio_presentacion(id,presentacion_id,precio_centavos,vigente_desde,usuario_id) VALUES
 (1,1,2500,'2026-01-01 00:00:00',1),(7,7,6000,'2026-01-01 00:00:00',1);
INSERT INTO ubicacion(id,nombre,permite_venta) VALUES (1,'Mostrador',1);
INSERT INTO lote(id,producto_id,numero,fecha_vencimiento) VALUES (1,1,'L1','2027-06-30'),(7,7,'L7','2027-06-30');
INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES
 (1,1,'COMPRA',5000,'s1',1,'1998-01-01 10:00:00'),(7,1,'COMPRA',5000,'s7',1,'1998-01-01 10:00:00');
INSERT INTO cliente(id,tipo_documento,numero_documento,nombre) VALUES (1,'CI','1','Uno');
INSERT INTO cuenta_puntos(id,cliente_id) VALUES (1,1);
INSERT INTO movimiento_puntos(id,cuenta_id,tipo,puntos,vence_el,programa_id,clave_operacion,usuario_id,fecha_hora)
 VALUES (1,1,'ACUMULACION',100000,'2999-12-01',1,'kp1',1,'1998-01-01 10:00:00');
INSERT INTO promocion(id,nombre,tipo,porcentaje_pb,vigente_desde) VALUES (1,'10%','PORCENTAJE',1000,'2026-01-01');
INSERT INTO punto_venta(id,nombre) VALUES (1,'Caja 1'),(2,'Caja 2');
INSERT INTO turno_caja(id,punto_venta_id,usuario_id,apertura_centavos,abierto_en) VALUES (1,1,1,10000,'1998-01-01 00:00:00');
""")

print("--- configuración fiscal")
def cfg(cid, desde, modo="FISCAL", modalidad=2, token="tok", cert=None, nit="123456789", rs="Farmacia Demo", sistema="SIS1", amb=2):
    db.execute("INSERT INTO config_fiscal(id,vigente_desde,modo_facturacion,nit,razon_social,codigo_ambiente,codigo_modalidad,codigo_sistema,referencia_token,referencia_certificado,creado_por)"
               " VALUES (?,?,?,?,?,?,?,?,?,?,1)", (cid, desde, modo, nit, rs, amb, modalidad, sistema, token, cert))
escenario("modo fiscal sin token", lambda: cfg(9, "2000-01-01 00:00:00", token=None), "check")
escenario("modo fiscal sin NIT", lambda: cfg(9, "2000-01-01 00:00:00", nit=" "), "check")
escenario("electrónica sin certificado", lambda: cfg(9, "2000-01-01 00:00:00", modalidad=1), "check")
escenario("electrónica con certificado", lambda: cfg(9, "2000-01-01 00:00:00", modalidad=1, cert="cert-ref"))
escenario("sin factura con datos mínimos", lambda: db.execute("INSERT INTO config_fiscal(id,vigente_desde,modo_facturacion,creado_por) VALUES (9,'2000-01-01 00:00:00','SIN_FACTURA',1)"))
cfg(1, "2000-01-01 00:00:00")
escenario("editar la configuración", lambda: db.execute("UPDATE config_fiscal SET nit='1' WHERE id=1"), "no se edita")
escenario("borrar la configuración", lambda: db.execute("DELETE FROM config_fiscal WHERE id=1"), "no se elimina")
check("plazos iniciales 48 / 48 / 72 / 72 horas",
      db.execute("SELECT horas_registro_evento,horas_envio_offline,horas_registro_contingencia_manual,horas_extension_cufd,tasa_credito_debito_pb FROM config_fiscal WHERE id=1").fetchone() == (48, 48, 72, 72, 1300))

print("--- sucursal, punto de venta, CUIS y CUFD")
db.executescript("""
INSERT INTO sucursal_fiscal(id,codigo_sucursal,nombre,direccion,municipio) VALUES (1,0,'Casa matriz','Av. Demo 123','La Paz');
INSERT INTO punto_venta_fiscal(id,punto_venta_id,sucursal_fiscal_id,codigo_punto_venta,estado) VALUES (1,1,1,0,'REGISTRADO');
""")
escenario("punto de venta 1 sin tipo", lambda: db.execute("INSERT INTO punto_venta_fiscal(punto_venta_id,sucursal_fiscal_id,codigo_punto_venta,estado) VALUES (2,1,1,'REGISTRADO')"), "check")
escenario("punto de venta repetido en la sucursal", lambda: db.execute("INSERT INTO punto_venta_fiscal(punto_venta_id,sucursal_fiscal_id,codigo_punto_venta,estado) VALUES (2,1,0,'REGISTRADO')"), "unique")
escenario("punto de venta 0 pendiente de registro", lambda: (db.execute("INSERT INTO sucursal_fiscal(id,codigo_sucursal,nombre,direccion,municipio) VALUES (2,1,'S','D','M')"),
          db.execute("INSERT INTO punto_venta_fiscal(punto_venta_id,sucursal_fiscal_id,codigo_punto_venta,estado) VALUES (2,2,0,'PENDIENTE_REGISTRO')")), "check")
db.executescript("""
INSERT INTO punto_venta_fiscal(id,punto_venta_id,sucursal_fiscal_id,codigo_punto_venta,codigo_tipo_punto_venta,nombre_siat,estado) VALUES (2,2,1,1,3,'Móvil','REGISTRADO');
INSERT INTO siat_cuis(id,punto_venta_fiscal_id,config_id,codigo_cuis,fecha_vigencia,obtenido_en) VALUES
 (1,1,1,'CUIS-1','2999-01-01T00:00:00.000','2026-11-30T08:00:00.000'),(2,2,1,'CUIS-2','2999-01-01T00:00:00.000','2026-11-30T08:00:00.000');
INSERT INTO siat_cufd(id,cuis_id,codigo_cufd,codigo_control,direccion,obtenido_en,fecha_vigencia) VALUES
 (1,1,'CUFD-1','CTRL1','Av. Demo 123','2026-12-01T00:00:00.000','2026-12-02T00:00:00.000'),
 (2,2,'CUFD-2','CTRL2','Av. Demo 123','2026-12-01T00:00:00.000','2026-12-02T00:00:00.000');
""")
escenario("segundo CUIS vigente del mismo punto", lambda: db.execute("INSERT INTO siat_cuis(punto_venta_fiscal_id,config_id,codigo_cuis,fecha_vigencia,obtenido_en) VALUES (1,1,'CUIS-X','2999-01-01T00:00:00.000','2026-11-30T08:00:00.000')"), "unique")
escenario("renovar el CUIS", lambda: (db.execute("UPDATE siat_cuis SET estado='REEMPLAZADO' WHERE id=1"), db.execute("INSERT INTO siat_cuis(punto_venta_fiscal_id,config_id,codigo_cuis,fecha_vigencia,obtenido_en) VALUES (1,1,'CUIS-N','2999-01-01T00:00:00.000','2026-12-01T08:00:00.000')")))
escenario("CUFD que vence antes de obtenerse", lambda: db.execute("INSERT INTO siat_cufd(cuis_id,codigo_cufd,codigo_control,direccion,obtenido_en,fecha_vigencia) VALUES (1,'C','K','D','2026-12-02T00:00:00.000','2026-12-01T00:00:00.000')"), "check")
escenario("editar un CUFD", lambda: db.execute("UPDATE siat_cufd SET codigo_control='X' WHERE id=1"), "no se editan")
escenario("fecha con formato inválido", lambda: db.execute("INSERT INTO siat_cufd(cuis_id,codigo_cufd,codigo_control,direccion,obtenido_en,fecha_vigencia) VALUES (1,'C','K','D','ayer','2026-12-01T00:00:00.000')"), "check")

print("--- catálogos y mapeos")
db.executescript("""
INSERT INTO siat_catalogo(catalogo,codigo,codigo_actividad,descripcion,sincronizado_en) VALUES
 ('PRODUCTOS_SERVICIOS','99991','ACT1','producto de prueba','2026-12-01'),
 ('UNIDAD_MEDIDA','1','','unidad de prueba','2026-12-01'),
 ('TIPO_METODO_PAGO','1','','efectivo de prueba','2026-12-01'),
 ('TIPO_METODO_PAGO','2','','tarjeta de prueba','2026-12-01'),
 ('TIPO_METODO_PAGO','9','','efectivo y tarjeta de prueba','2026-12-01'),
 ('TIPO_METODO_PAGO','7','','otro de prueba','2026-12-01'),
 ('TIPO_DOCUMENTO_IDENTIDAD','1','','CI de prueba','2026-12-01'),
 ('MOTIVOS_ANULACION','1','','motivo de prueba','2026-12-01'),
 ('EVENTOS_SIGNIFICATIVOS','2','','corte de internet de prueba','2026-12-01');
""")
escenario("producto con código inexistente", lambda: db.execute("INSERT INTO producto_siat VALUES (1,'ACT1','00000')"), "catálogo")
escenario("producto con actividad que no corresponde", lambda: db.execute("INSERT INTO producto_siat VALUES (1,'OTRA','99991')"), "catálogo")
escenario("unidad inexistente", lambda: db.execute("INSERT INTO presentacion_siat VALUES (1,'99')"), "catálogo")
escenario("tipo de documento inexistente", lambda: db.execute("INSERT INTO tipo_documento_siat VALUES ('CI','99')"), "catálogo")
escenario("método de pago inexistente", lambda: db.execute("UPDATE medio_pago SET codigo_siat=99 WHERE codigo='EFECTIVO'"), "catálogo")
escenario("combinación con método inexistente", lambda: db.execute("INSERT INTO metodo_pago_combinacion VALUES (1,2,'99')"), "catálogo")
escenario("combinación con medios en orden inverso", lambda: db.execute("INSERT INTO metodo_pago_combinacion VALUES (2,1,'9')"), "check")
db.executescript("""
INSERT INTO producto_siat VALUES (1,'ACT1','99991'),(7,'ACT1','99991');
INSERT INTO presentacion_siat VALUES (1,'1'),(7,'1');
INSERT INTO tipo_documento_siat VALUES ('CI','1');
UPDATE medio_pago SET codigo_siat=1 WHERE codigo='EFECTIVO';
UPDATE medio_pago SET codigo_siat=2 WHERE codigo='TARJETA';
""")
check("catálogos sin sincronizar se señalan", db.execute("SELECT count(*) FROM v_siat_catalogo_desactualizado").fetchone()[0] == 15)
db.executescript("""
INSERT INTO siat_sincronizacion(catalogo,punto_venta_fiscal_id,fecha_hora,cantidad,estado)
SELECT catalogo, 1, strftime('%Y-%m-%dT%H:%M:%S', datetime('now','-4 hours')), 1, 'OK' FROM v_siat_catalogo_desactualizado;
""")
check("catálogos sincronizados hoy no se señalan", db.execute("SELECT count(*) FROM v_siat_catalogo_desactualizado").fetchone()[0] == 0)
check("preparación: solo faltan los medios QR y transferencia",
      [(r[1], r[2]) for r in db.execute("SELECT * FROM v_fiscal_preparacion")] == [("MEDIOS_DE_PAGO_SIN_CODIGO_SIAT", 2)])
db.executescript("UPDATE medio_pago SET codigo_siat=7 WHERE codigo IN ('QR','TRANSFERENCIA');")
check("preparación: lo único que puede faltar es un CUFD de hoy (las fechas de prueba son fijas)",
      {r[1] for r in db.execute("SELECT * FROM v_fiscal_preparacion")} <= {"SIN_CUFD_VIGENTE"})

# ---------------------------------------------------------------- ventas y documentos de prueba
def vender(vid, numero, *, canje=True, fecha=FECHA, medios=None, minima=False):
    """Venta de ejemplo: A (P1 x2 a 25,00 con promoción de 5,00) y B (P7 x1 a 60,00); con canje de Bs 20."""
    lineas = [(1, 1, 1, 2, 2500, 500, 857 if canje else 0)] if minima is False else [(1, 1, 1, 1, 2500, 0, 0)]
    if not minima:
        lineas.append((7, 7, 7, 1, 6000, 0, 1143 if canje else 0))
    bruto = sum(c * p for _, _, _, c, p, _, _ in lineas)
    dl = sum(d for *_, d, _ in lineas)
    cj = sum(k for *_, k in lineas)
    total = bruto - dl - cj
    local = db.execute("SELECT date(?, '-4 hours')", (fecha,)).fetchone()[0]
    db.execute("INSERT INTO venta(id,punto_venta_id,numero,turno_id,usuario_id,cliente_id,programa_id,fecha_hora,fecha_local,bruto_centavos,descuento_lineas_centavos,descuento_adicional_centavos,total_centavos,clave_operacion)"
               " VALUES (?,1,?,1,1,1,1,?,?,?,?,?,?,?)", (vid, numero, fecha, local, bruto, dl, cj, total, f"v{vid}"))
    for i, (prod, pres, pid, cant, precio, desc, canje_l) in enumerate(lineas, 1):
        did, mid = vid * 10 + i, vid * 100 + i
        db.execute("INSERT INTO venta_detalle(id,venta_id,linea,presentacion_id,producto_id,precio_presentacion_id,descripcion,factor,cantidad,cantidad_base,precio_unitario_centavos,bruto_centavos,descuento_centavos,neto_centavos,categoria_control_id,es_antimicrobiano,elegible_puntos,canje_asignado_centavos)"
                   " VALUES (?,?,?,?,?,?,'d',1,?,?,?,?,?,?,1,0,1,?)", (did, vid, i, pres, prod, pid, cant, cant, precio, cant * precio, desc, cant * precio - desc, canje_l))
        db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora)"
                   " VALUES (?,?,1,'VENTA',?,'VENTA_DETALLE',?,?,1,?)", (9000 + mid, prod, -cant, did, f"m{mid}", fecha))
        db.execute("INSERT INTO venta_detalle_lote(id,venta_detalle_id,lote_id,ubicacion_id,cantidad_base,movimiento_stock_id) VALUES (?,?,?,1,?,?)", (mid, did, prod, cant, 9000 + mid))
        if desc:
            db.execute("INSERT INTO descuento_aplicado(venta_id,venta_detalle_id,origen,promocion_id,descripcion,monto_centavos,usuario_id) VALUES (?,?,'PROMOCION',1,'p',?,1)", (vid, did, desc))
    if canje:
        pts = cj // 10
        db.execute("INSERT INTO movimiento_puntos(id,cuenta_id,tipo,puntos,programa_id,venta_id,clave_operacion,usuario_id,fecha_hora) VALUES (?,1,'CANJE',?,1,?,?,1,?)", (vid * 100 + 90, -pts, vid, f"kc{vid}", fecha))
        db.execute("INSERT INTO asignacion_puntos VALUES (1,?,?)", (vid * 100 + 90, pts))
        db.execute("INSERT INTO descuento_aplicado(venta_id,origen,movimiento_puntos_id,descripcion,monto_centavos,usuario_id) VALUES (?,'PUNTOS',?,'puntos',?,1)", (vid, vid * 100 + 90, cj))
    base = sum(c * p - d - k for _, _, _, c, p, d, k in lineas)
    puntos = base // 1000
    if puntos:
        db.execute("INSERT INTO movimiento_puntos(id,cuenta_id,tipo,puntos,vence_el,programa_id,venta_id,clave_operacion,usuario_id,fecha_hora) VALUES (?,1,'ACUMULACION',?,'2999-12-01',1,?,?,1,?)", (vid * 100 + 95, puntos, vid, f"ka{vid}", fecha))
    db.execute("INSERT INTO acumulacion_venta VALUES (?,1,1,?,?)", (vid, base, puntos))
    for medio, monto in (medios or [(1, total)]):
        db.execute("INSERT INTO pago(venta_id,medio_pago_id,monto_centavos,entregado_centavos,referencia) VALUES (?,?,?,?,?)",
                   (vid, medio, monto, monto, "REF" if medio != 1 else None))
    return vid

def emitir(vid, numero, *, estado="GENERADA", tipo_emision=1, evento=None, fecha=EMISION, cufd=1, config=1, pvf=1, metodo="1",
           total=None, adicional=None, sujeto=None, tarjeta=None, detalle="ok", cuf=None, sector=1, sin_xml=False):
    v = db.execute("SELECT total_centavos, descuento_adicional_centavos FROM venta WHERE id=?", (vid,)).fetchone()
    total = v[0] if total is None else total
    adicional = v[1] if adicional is None else adicional
    sujeto = total if sujeto is None else sujeto
    cuf = cuf or generar_cuf(123456789, "".join(c for c in fecha if c.isdigit()), 0, 2, tipo_emision, 1, sector, numero, 0, "CTRL1")
    db.execute("INSERT INTO documento_fiscal(codigo_documento_sector,venta_id,config_id,punto_venta_fiscal_id,cufd_id,numero,tipo_emision,tipo_factura,fecha_emision,cuf,"
               "codigo_tipo_documento_identidad,numero_documento,nombre_razon_social,codigo_cliente,codigo_metodo_pago,numero_tarjeta_ofuscado,monto_total_centavos,"
               "monto_total_sujeto_iva_centavos,descuento_adicional_centavos,codigo_moneda,monto_total_moneda_centavos,leyenda,usuario,evento_id)"
               " VALUES (?,?,?,?,?,?,?,1,?,?,'1','1','Uno','C1',?,?,?,?,?,'1',?,'Ley 453','cajero',?)",
               (sector, vid, config, pvf, cufd, numero, tipo_emision, fecha, cuf, metodo, tarjeta, total, sujeto, adicional, total, evento))
    did = db.execute("SELECT last_insert_rowid()").fetchone()[0]
    if detalle != "ninguno":
        for i, d in enumerate(db.execute("SELECT id, producto_id, cantidad, precio_unitario_centavos, descuento_centavos FROM venta_detalle WHERE venta_id=? ORDER BY linea", (vid,)).fetchall(), 1):
            if detalle == "sin_B" and i == 2:
                continue
            desc = 0 if (detalle == "descuento_cero" and i == 1) else d[4]
            sin = "11111" if (detalle == "codigo_distinto" and i == 1) else "99991"
            db.execute("INSERT INTO documento_fiscal_detalle(documento_id,linea,venta_detalle_id,actividad_economica,codigo_producto_sin,codigo_producto,descripcion,cantidad,unidad_medida,precio_unitario_centavos,monto_descuento_centavos,subtotal_centavos)"
                       " VALUES (?,?,?,'ACT1',?,?,'d',?,'1',?,?,?)", (did, i, d[0], sin, f"P{d[1]}", d[2], d[3], desc, d[2] * d[3] - desc))
    if not sin_xml:
        db.execute("INSERT INTO documento_fiscal_xml VALUES (?,'<facturaElectronicaCompraVenta/>',?)", (did, "a" * 64))
    if estado != "GENERADA":
        cod = {"PENDIENTE": 901, "OBSERVADA": 904, "VALIDADA": 908}[estado]
        db.execute("UPDATE documento_fiscal SET estado=?, codigo_estado_siat=?, codigo_recepcion='R1' WHERE id=?", (estado, cod, did))
    return did

print("--- venta de ejemplo y mapeo de descuentos")
vender(1, 1)
check("la venta 1 vale 85,00 con bruto 110,00, promoción 5,00 y canje 20,00",
      db.execute("SELECT bruto_centavos, descuento_lineas_centavos, descuento_adicional_centavos, total_centavos FROM venta WHERE id=1").fetchone() == (11000, 500, 2000, 8500))
check("sin factura queda señalada en modo fiscal", problemas(1) == ["MODO_FISCAL_SIN_FACTURA"])
d1 = emitir(1, 1)
check("factura con mapeo completo, sin descuadres", problemas(1) == [])
check("detalle: montoDescuento 5,00 en A, subTotal 45,00 y 60,00; descuentoAdicional 20,00; total 85,00",
      db.execute("SELECT group_concat(monto_descuento_centavos||':'||subtotal_centavos, ' ') FROM documento_fiscal_detalle WHERE documento_id=?", (d1,)).fetchone()[0] == "500:4500 0:6000"
      and db.execute("SELECT descuento_adicional_centavos, monto_total_centavos, monto_total_sujeto_iva_centavos FROM documento_fiscal WHERE id=?", (d1,)).fetchone() == (2000, 8500, 8500))
check("ninguna línea con precio ni subtotal en cero", db.execute("SELECT count(*) FROM documento_fiscal_detalle WHERE precio_unitario_centavos = 0 OR subtotal_centavos = 0").fetchone()[0] == 0)

def nuevo(vid, n, **kw):
    vender(vid, n)
    emitir(vid, n, **kw)
    return vid
escenario("total de la factura distinto al de la venta", lambda: nuevo(2, 2, total=8400), problemas_esperados=["FACTURA_TOTAL_NO_COINCIDE", "FACTURA_TOTAL_NO_CUADRA"])
escenario("descuento adicional omitido", lambda: nuevo(2, 2, adicional=0), problemas_esperados=["FACTURA_DESCUENTO_ADICIONAL_NO_COINCIDE", "FACTURA_TOTAL_NO_CUADRA"])
escenario("sujeto a IVA distinto del total", lambda: nuevo(2, 2, sujeto=8000), problemas_esperados=["FACTURA_SUJETO_IVA_NO_CUADRA"])
escenario("descuento de línea omitido", lambda: nuevo(2, 2, detalle="descuento_cero"), problemas_esperados=["FACTURA_LINEA_NO_COINCIDE", "FACTURA_SUBTOTALES_NO_COINCIDEN", "FACTURA_TOTAL_NO_CUADRA"])
escenario("línea omitida", lambda: nuevo(2, 2, detalle="sin_B"), problemas_esperados=["FACTURA_LINEA_NO_COINCIDE", "FACTURA_SUBTOTALES_NO_COINCIDEN", "FACTURA_TOTAL_NO_CUADRA"])
escenario("sin detalle", lambda: nuevo(2, 2, detalle="ninguno"), problemas_esperados=["FACTURA_LINEA_NO_COINCIDE", "FACTURA_SUBTOTALES_NO_COINCIDEN", "FACTURA_TOTAL_NO_CUADRA"])
escenario("código SIN distinto al mapeado", lambda: nuevo(2, 2, detalle="codigo_distinto"), problemas_esperados=["FACTURA_CODIGOS_SIN_NO_COINCIDEN"])
escenario("producto sin código SIN", lambda: (db.execute("DELETE FROM producto_siat WHERE producto_id=7"), nuevo(2, 2))[1], problemas_esperados=["FACTURA_CODIGOS_SIN_NO_COINCIDEN"])
escenario("venta sin canje: sin descuento adicional", lambda: (vender(2, 2, canje=False), emitir(2, 2), 2)[2], problemas_esperados=[])
escenario("detalle con subtotal incorrecto (tabla de detalle)", lambda: (vender(2, 2), emitir(2, 2, detalle="ninguno"), db.execute("INSERT INTO documento_fiscal_detalle(documento_id,linea,actividad_economica,codigo_producto_sin,codigo_producto,descripcion,cantidad,unidad_medida,precio_unitario_centavos,monto_descuento_centavos,subtotal_centavos) VALUES (2,9,'A','1','P','d',1,'1',100,0,99)")), "check")
escenario("venta sin configuración vigente a su fecha", lambda: (vender(2, 2, fecha="1999-06-01 15:00:00"), 2)[1], problemas_esperados=["SIN_CONFIGURACION_FISCAL"])

print("--- método de pago")
escenario("pago en efectivo con código de tarjeta", lambda: nuevo(2, 2, metodo="2"), problemas_esperados=["FACTURA_METODO_PAGO_NO_COINCIDE"])
escenario("pago mixto sin regla", lambda: (vender(2, 2, medios=[(1, 4000), (2, 4500)]), emitir(2, 2, metodo="9"), 2)[2], problemas_esperados=["METODO_PAGO_MIXTO_SIN_REGLA"])
escenario("pago mixto con regla", lambda: (db.execute("INSERT INTO metodo_pago_combinacion VALUES (1,2,'9')"), vender(2, 2, medios=[(1, 4000), (2, 4500)]), emitir(2, 2, metodo="9"), 2)[3], problemas_esperados=[])
escenario("pago mixto con otro código", lambda: (db.execute("INSERT INTO metodo_pago_combinacion VALUES (1,2,'9')"), vender(2, 2, medios=[(1, 4000), (2, 4500)]), emitir(2, 2, metodo="2"), 2)[3], problemas_esperados=["METODO_PAGO_MIXTO_SIN_REGLA"])
escenario("número de tarjeta completo", lambda: nuevo(2, 2, tarjeta="4797123412347896"), "check")
escenario("número de tarjeta ofuscado", lambda: nuevo(2, 2, metodo="2", tarjeta="4797000000007896"))

print("--- CUFD, numeración y estados")
escenario("emisión antes de obtener el CUFD", lambda: nuevo(2, 2, fecha="2026-11-30T23:00:00.000"), "cufd")
escenario("emisión en línea con el CUFD vencido", lambda: nuevo(2, 2, fecha="2026-12-02T00:00:01.000"), "cufd")
escenario("CUFD de otro punto de venta", lambda: nuevo(2, 2, cufd=2), "cufd")
escenario("emisión con configuración sin facturación", lambda: (db.execute("INSERT INTO config_fiscal(id,vigente_desde,modo_facturacion,creado_por) VALUES (2,'2001-01-01 00:00:00','SIN_FACTURA',1)"), nuevo(2, 2, config=2)), "cufd")
escenario("fuera de línea sin evento", lambda: nuevo(2, 2, tipo_emision=2), "check")
db.execute("INSERT INTO siat_evento(id,punto_venta_fiscal_id,codigo_evento,descripcion,cufd_evento_id,fecha_inicio) VALUES (1,1,'2','corte de internet',1,'2026-12-01T22:00:00.000')")
escenario("fuera de línea dentro de la extensión de 72 h", lambda: nuevo(2, 2, tipo_emision=2, evento=1, fecha="2026-12-04T23:59:00.000"))
escenario("fuera de línea más allá de las 72 h", lambda: nuevo(2, 2, tipo_emision=2, evento=1, fecha="2026-12-05T00:00:01.000"), "cufd")
escenario("número de factura repetido", lambda: nuevo(2, 1), "unique")
escenario("dos facturas activas para una venta", lambda: emitir(1, 5), "unique")
escenario("evento con código inexistente", lambda: db.execute("INSERT INTO siat_evento(punto_venta_fiscal_id,codigo_evento,descripcion,cufd_evento_id,fecha_inicio,estado,fecha_fin) VALUES (2,'99','x',2,'2026-12-01T22:00:00.000','CERRADO','2026-12-01T23:00:00.000')"), "catálogo")
escenario("dos eventos abiertos en el mismo punto", lambda: db.execute("INSERT INTO siat_evento(punto_venta_fiscal_id,codigo_evento,descripcion,cufd_evento_id,fecha_inicio) VALUES (1,'2','x',1,'2026-12-02T00:00:00.000')"), "unique")
escenario("valida la factura", lambda: db.execute("UPDATE documento_fiscal SET estado='VALIDADA', codigo_estado_siat=908, codigo_recepcion='R1' WHERE id=1"))
escenario("validada sin código 908", lambda: db.execute("UPDATE documento_fiscal SET estado='VALIDADA', codigo_estado_siat=904 WHERE id=1"), "check")
escenario("observada permite emitir otra factura", lambda: (db.execute("UPDATE documento_fiscal SET estado='OBSERVADA', codigo_estado_siat=904 WHERE id=1"), emitir(1, 2)))
escenario("de observada no se vuelve atrás", lambda: (db.execute("UPDATE documento_fiscal SET estado='OBSERVADA', codigo_estado_siat=904 WHERE id=1"), db.execute("UPDATE documento_fiscal SET estado='VALIDADA', codigo_estado_siat=908 WHERE id=1")), "no permitido")
escenario("validada no vuelve a pendiente", lambda: (db.execute("UPDATE documento_fiscal SET estado='VALIDADA', codigo_estado_siat=908 WHERE id=1"), db.execute("UPDATE documento_fiscal SET estado='PENDIENTE', codigo_estado_siat=901 WHERE id=1")), "no permitido")
escenario("anular sin anulación confirmada", lambda: (db.execute("UPDATE documento_fiscal SET estado='VALIDADA', codigo_estado_siat=908 WHERE id=1"), db.execute("UPDATE documento_fiscal SET estado='ANULADA' WHERE id=1")), "no permitido")
escenario("editar el monto", lambda: db.execute("UPDATE documento_fiscal SET monto_total_centavos=1 WHERE id=1"), "solo cambia")
escenario("editar la respuesta", lambda: db.execute("UPDATE documento_fiscal SET respuesta='ok' WHERE id=1"))
escenario("borrar un documento", lambda: db.execute("DELETE FROM documento_fiscal WHERE id=1"), "no se eliminan")
escenario("cargar detalle tras validar", lambda: (db.execute("UPDATE documento_fiscal SET estado='VALIDADA', codigo_estado_siat=908 WHERE id=1"),
          db.execute("INSERT INTO documento_fiscal_detalle(documento_id,linea,actividad_economica,codigo_producto_sin,codigo_producto,descripcion,cantidad,unidad_medida,precio_unitario_centavos,subtotal_centavos) VALUES (1,9,'A','1','P','d',1,'1',100,100)")), "generada")
escenario("detalle con subtotal que no cuadra", lambda: (vender(2, 2), emitir(2, 2, detalle="ninguno"), db.execute("INSERT INTO documento_fiscal_detalle(documento_id,linea,actividad_economica,codigo_producto_sin,codigo_producto,descripcion,cantidad,unidad_medida,precio_unitario_centavos,subtotal_centavos) VALUES (2,9,'A','1','P','d',1,'1',100,99)")), "check")
escenario("XML con hash de longitud incorrecta", lambda: db.execute("INSERT INTO documento_fiscal_xml VALUES (1,'<x/>','abc')"), "check")
check("el CUF de la factura coincide con el algoritmo documentado",
      db.execute("SELECT cuf FROM documento_fiscal WHERE id=1").fetchone()[0] == generar_cuf(123456789, "20261201110000000", 0, 2, 1, 1, 1, 1, 0, "CTRL1"))
check("módulo 11 del ejemplo oficial", modulo11("00001234567892019011316372123100001110100000000010000") == 1)

print("--- sin factura")
def en_modo_sin_factura(fn):
    db.execute("INSERT INTO config_fiscal(id,vigente_desde,modo_facturacion,creado_por) VALUES (2,'2026-06-01 00:00:00','SIN_FACTURA',1)")
    return fn()
escenario("modo sin factura exige el registro", lambda: en_modo_sin_factura(lambda: vender(2, 2)), problemas_esperados=["MODO_SIN_FACTURA_SIN_REGISTRO"])
escenario("modo sin factura con registro", lambda: en_modo_sin_factura(lambda: (vender(2, 2), db.execute("INSERT INTO venta_sin_factura VALUES (2,2,'farmacia no obligada')"), 2)[2]), problemas_esperados=[])
escenario("registrar sin factura con la configuración fiscal", lambda: (vender(2, 2), db.execute("INSERT INTO venta_sin_factura VALUES (2,1,'x')")), "solo se registra")
escenario("sin factura sin motivo", lambda: en_modo_sin_factura(lambda: (vender(2, 2), db.execute("INSERT INTO venta_sin_factura VALUES (2,2,' ')"))), "check")
escenario("sin factura de una venta anterior al cambio de modo", lambda: en_modo_sin_factura(lambda: (vender(2, 2, fecha="2026-03-01 15:00:00"), db.execute("INSERT INTO venta_sin_factura VALUES (2,2,'x')"), 2)[2]), problemas_esperados=["MODO_FISCAL_SIN_FACTURA", "SIN_FACTURA_EN_MODO_FISCAL"])

print("--- anulación y reversión (hasta el día 9 del mes siguiente)")
def validar(did):
    db.execute("UPDATE documento_fiscal SET estado='VALIDADA', codigo_estado_siat=908, codigo_recepcion='R1' WHERE id=?", (did,))
def anular(cuando="2026-12-15T10:00:00.000", motivo="1", did=1):
    db.execute("INSERT INTO siat_anulacion(documento_id,codigo_motivo,solicitada_en,usuario_id) VALUES (?,?,?,1)", (did, motivo, cuando))
escenario("anular un documento no validado", lambda: anular(), "no se puede anular")
escenario("anular dentro del plazo", lambda: (validar(1), anular()))
escenario("último momento del plazo (9 de enero)", lambda: (validar(1), anular("2027-01-09T23:59:59.000")))
escenario("un segundo después del plazo", lambda: (validar(1), anular("2027-01-10T00:00:00.000")), "no se puede anular")
escenario("motivo inexistente", lambda: (validar(1), anular(motivo="99")), "no se puede anular")
escenario("dos anulaciones vigentes", lambda: (validar(1), anular(), anular()), "unique")
def anulada():
    validar(1); anular()
    db.execute("UPDATE siat_anulacion SET estado='CONFIRMADA', codigo_recepcion='A1' WHERE documento_id=1")
    db.execute("UPDATE documento_fiscal SET estado='ANULADA' WHERE id=1")
escenario("anulación confirmada anula el documento", anulada)
escenario("revertir una anulación confirmada", lambda: (anulada(), db.execute("INSERT INTO siat_reversion(anulacion_id,solicitada_en,usuario_id) VALUES (1,'2026-12-20T10:00:00.000',1)")))
escenario("revertir fuera de plazo", lambda: (anulada(), db.execute("INSERT INTO siat_reversion(anulacion_id,solicitada_en,usuario_id) VALUES (1,'2027-01-10T00:00:00.000',1)")), "no se puede revertir")
escenario("revertir una anulación solicitada", lambda: (validar(1), anular(), db.execute("INSERT INTO siat_reversion(anulacion_id,solicitada_en,usuario_id) VALUES (1,'2026-12-20T10:00:00.000',1)")), "no se puede revertir")
def revertida():
    anulada()
    db.execute("INSERT INTO siat_reversion(anulacion_id,solicitada_en,usuario_id) VALUES (1,'2026-12-20T10:00:00.000',1)")
    db.execute("UPDATE siat_reversion SET estado='CONFIRMADA', codigo_recepcion='V1' WHERE id=1")
    db.execute("UPDATE documento_fiscal SET estado='VALIDADA' WHERE id=1")
escenario("la reversión devuelve el documento a validado", revertida)
escenario("un documento revertido no se anula otra vez", lambda: (revertida(), anular()), "no se puede anular")
escenario("revertir solo una vez", lambda: (revertida(), db.execute("INSERT INTO siat_reversion(anulacion_id,solicitada_en,usuario_id) VALUES (1,'2026-12-21T10:00:00.000',1)")), "no se puede revertir")
escenario("volver a validado sin reversión confirmada", lambda: (anulada(), db.execute("UPDATE documento_fiscal SET estado='VALIDADA' WHERE id=1")), "no permitido")

print("--- notas de crédito-débito")
validar(1)
db.execute("INSERT INTO devolucion(id,venta_id,tipo,turno_id,usuario_id,motivo,neto_devuelto_centavos,reembolso_centavos,clave_operacion) VALUES (1,1,'DEVOLUCION',1,1,'cliente',6000,0,'d1')")
def nota(sector=24, origen=1, devolucion=1, numero=1, devuelto=6000, efectivo=780, original=8500):
    cuf = generar_cuf(123456789, "20261201120000000", 0, 2, 1, 1, sector, numero, 0, "CTRL1")
    db.execute("INSERT INTO documento_fiscal(codigo_documento_sector,devolucion_id,documento_origen_id,config_id,punto_venta_fiscal_id,cufd_id,numero,tipo_emision,tipo_factura,fecha_emision,cuf,codigo_tipo_documento_identidad,numero_documento,codigo_cliente,monto_total_centavos,monto_total_sujeto_iva_centavos,codigo_moneda,monto_total_moneda_centavos,leyenda,usuario)"
               " VALUES (?,?,?,1,1,1,?,1,1,'2026-12-01T12:00:00.000',?,'1','1','C1',?,?,'1',?,'Ley 453','cajero')", (sector, devolucion, origen, numero, cuf, devuelto, devuelto, devuelto))
    did = db.execute("SELECT last_insert_rowid()").fetchone()[0]
    db.execute("INSERT INTO nota_credito_debito VALUES (?,?,?,?,?,?,?,?,?)", (did, numero, 1, "cuf-origen", "2026-12-01T11:00:00.000", original, devuelto, 0, efectivo))
    return did
escenario("nota con el 13 % del monto devuelto", lambda: nota())
escenario("nota con efectivo incorrecto", lambda: nota(efectivo=781), "efectivo")
escenario("nota que redondea HALF-UP (5,05 -> 0,66)", lambda: nota(devuelto=505, efectivo=66))
escenario("nota de descuento (sector 47)", lambda: nota(sector=47))
escenario("nota sobre factura no validada", lambda: (vender(2, 2), emitir(2, 2), db.execute("INSERT INTO devolucion(id,venta_id,tipo,turno_id,usuario_id,motivo,neto_devuelto_centavos,reembolso_centavos,clave_operacion) VALUES (2,2,'DEVOLUCION',1,1,'x',1,0,'d2')"), nota(origen=2, devolucion=2)), "factura validada")
escenario("nota con devolución de otra venta", lambda: (vender(2, 2), emitir(2, 2, estado="VALIDADA"), db.execute("INSERT INTO devolucion(id,venta_id,tipo,turno_id,usuario_id,motivo,neto_devuelto_centavos,reembolso_centavos,clave_operacion) VALUES (2,2,'DEVOLUCION',1,1,'x',1,0,'d2')"), nota(devolucion=2)), "misma venta")
escenario("nota con monto devuelto mayor al original", lambda: nota(devuelto=9000, efectivo=1170), "check")
escenario("sector no permitido", lambda: nota(sector=2), "check")

print("--- contingencia, paquetes y envíos")
db.execute("UPDATE siat_evento SET estado='CERRADO', fecha_fin='2026-12-02T01:00:00.000' WHERE id=1")
escenario("evento cerrado sin fin", lambda: db.execute("INSERT INTO siat_evento(punto_venta_fiscal_id,codigo_evento,descripcion,cufd_evento_id,fecha_inicio,estado) VALUES (2,'2','x',2,'2026-12-01T22:00:00.000','CERRADO')"), "check")
escenario("evento registrado sin código de recepción", lambda: db.execute("UPDATE siat_evento SET estado='REGISTRADO' WHERE id=1"), "check")
escenario("evento registrado no se modifica", lambda: (db.execute("UPDATE siat_evento SET estado='REGISTRADO', codigo_recepcion_evento='E1' WHERE id=1"), db.execute("UPDATE siat_evento SET estado='ERROR' WHERE id=1")), "no se modifica")
def paquete(n_docs, cantidad=None, evento=1):
    for i in range(n_docs):
        vender(100 + i, 100 + i, minima=True, canje=False)
        emitir(100 + i, 100 + i, tipo_emision=2, evento=evento, fecha="2026-12-02T02:00:00.000", metodo="1")
    db.execute("INSERT INTO siat_paquete(id,evento_id,cantidad,hash_sha256) VALUES (1,?,?,?)", (evento, cantidad or max(n_docs, 1), "b" * 64))
    for i in range(n_docs):
        db.execute("INSERT INTO siat_paquete_documento SELECT 1, id FROM documento_fiscal WHERE venta_id=?", (100 + i,))
escenario("paquete de 3 facturas", lambda: paquete(3))
escenario("paquete declara una cantidad distinta", lambda: (paquete(3, cantidad=2), check("  señalado", db.execute("SELECT count(*) FROM v_siat_paquete_descuadre").fetchone()[0] == 1))[0])
escenario("paquete de 501", lambda: db.execute("INSERT INTO siat_paquete(evento_id,cantidad,hash_sha256) VALUES (1,501,?)", ("b" * 64,)), "check")
escenario("el paquete de 500 rechaza la factura 501", lambda: paquete(501, cantidad=500), "ya tiene 500")
escenario("factura en línea dentro de un paquete", lambda: (db.execute("INSERT INTO siat_paquete(id,evento_id,cantidad,hash_sha256) VALUES (1,1,1,?)", ("b" * 64,)), db.execute("INSERT INTO siat_paquete_documento VALUES (1,1)")), "fuera de línea")
escenario("factura en dos paquetes", lambda: (paquete(1), db.execute("INSERT INTO siat_paquete(id,evento_id,cantidad,hash_sha256) VALUES (2,1,1,?)", ("b" * 64,)), db.execute("INSERT INTO siat_paquete_documento SELECT 2, id FROM documento_fiscal WHERE venta_id=100")), "unique")
escenario("envío pendiente duplicado", lambda: (db.execute("INSERT INTO siat_envio(tipo,documento_id) VALUES ('RECEPCION_FACTURA',1)"), db.execute("INSERT INTO siat_envio(tipo,documento_id) VALUES ('RECEPCION_FACTURA',1)")), "unique")
escenario("reenviar tras un error", lambda: (db.execute("INSERT INTO siat_envio(tipo,documento_id) VALUES ('RECEPCION_FACTURA',1)"), db.execute("UPDATE siat_envio SET estado='ERROR', intentos=1, ultimo_error='sin red'"), db.execute("INSERT INTO siat_envio(tipo,documento_id) VALUES ('RECEPCION_FACTURA',1)")))
escenario("envío sin objeto", lambda: db.execute("INSERT INTO siat_envio(tipo) VALUES ('RECEPCION_FACTURA')"), "check")
escenario("envío de dos objetos a la vez", lambda: db.execute("INSERT INTO siat_envio(tipo,documento_id,evento_id) VALUES ('RECEPCION_FACTURA',1,1)"), "check")

print("--- alertas de plazos")
def alertas(): return sorted(r[0] for r in db.execute("SELECT alerta FROM v_siat_alertas"))
def alerta(nombre, preparar, esperada, presente=True):
    def f():
        preparar()
        check(f"  {nombre}: {alertas()}", (esperada in alertas()) == presente)
    escenario(nombre, f)
EVT = "INSERT INTO siat_evento(id,punto_venta_fiscal_id,codigo_evento,descripcion,cufd_evento_id,fecha_inicio,estado,fecha_fin) VALUES (?,?,'2','x',?,?,?,?)"
alerta("evento cerrado hace años sin registrar", lambda: db.execute(EVT, (5, 2, 2, "2020-01-01T00:00:00.000", "CERRADO", "2020-01-01T03:00:00.000")), "EVENTO_SIN_REGISTRAR_FUERA_DE_PLAZO")
alerta("evento cerrado en el futuro", lambda: db.execute(EVT, (5, 2, 2, "2999-01-01T00:00:00.000", "CERRADO", "2999-01-01T03:00:00.000")), "EVENTO_SIN_REGISTRAR_FUERA_DE_PLAZO", presente=False)
alerta("evento abierto hace años (más de 72 h)", lambda: db.execute("INSERT INTO siat_evento(id,punto_venta_fiscal_id,codigo_evento,descripcion,cufd_evento_id,fecha_inicio) VALUES (5,2,'2','x',2,'2020-01-01T00:00:00.000')"), "EVENTO_ABIERTO_SUPERA_LA_EXTENSION_DEL_CUFD")
alerta("evento abierto hoy", lambda: db.execute("INSERT INTO siat_evento(id,punto_venta_fiscal_id,codigo_evento,descripcion,cufd_evento_id,fecha_inicio) VALUES (5,2,'2','x',2,strftime('%Y-%m-%dT%H:%M:%S.000', datetime('now','-4 hours')))"), "EVENTO_ABIERTO_SUPERA_LA_EXTENSION_DEL_CUFD", presente=False)
def offline_sin_enviar(fin):
    db.execute(EVT, (6, 1, 1, "2020-01-01T00:00:00.000" if fin < "2100" else "2999-01-01T00:00:00.000", "CERRADO", fin))
    vender(2, 2, minima=True, canje=False)
    emitir(2, 2, tipo_emision=2, evento=6, fecha="2026-12-02T02:00:00.000")
alerta("facturas fuera de línea sin enviar tras el plazo", lambda: offline_sin_enviar("2020-01-01T03:00:00.000"), "FACTURAS_OFFLINE_SIN_ENVIAR_FUERA_DE_PLAZO")
alerta("facturas fuera de línea dentro del plazo", lambda: offline_sin_enviar("2999-01-01T03:00:00.000"), "FACTURAS_OFFLINE_SIN_ENVIAR_FUERA_DE_PLAZO", presente=False)
def cuis_nuevo(dias):
    db.execute("UPDATE siat_cuis SET estado='REEMPLAZADO' WHERE id=1")
    db.execute("INSERT INTO siat_cuis(punto_venta_fiscal_id,config_id,codigo_cuis,fecha_vigencia,obtenido_en) VALUES (1,1,'CUIS-Z',strftime('%Y-%m-%dT%H:%M:%S.000', datetime('now','-4 hours','+' || ? || ' days')),'2026-11-30T08:00:00.000')", (dias,))
alerta("CUIS que vence en 2 días", lambda: cuis_nuevo(2), "CUIS_POR_VENCER")
alerta("CUIS que vence en 30 días", lambda: cuis_nuevo(30), "CUIS_POR_VENCER", presente=False)
print("fallos:", fallos)
