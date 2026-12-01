import sqlite3, sys

db = sqlite3.connect(":memory:", isolation_level=None)
db.execute("PRAGMA foreign_keys = ON")
db.execute("PRAGMA recursive_triggers = ON")
for ruta in sys.argv[1:]:
    db.executescript(open(ruta, encoding="utf-8").read())

FECHA = "2026-12-01 15:00:00"
db.executescript("""
INSERT INTO usuario(id,nombre,rol) VALUES (1,'cajero','CAJERO'),(2,'regente','REGENTE'),(3,'supervisor','SUPERVISOR');
INSERT INTO principio_activo(id,nombre) VALUES (1,'paracetamol'),(2,'diazepam'),(3,'insulina'),(4,'morfina');
INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,categoria_control_id,cadena_frio,unidad_base) VALUES
 (1,'P1','MEDICAMENTO','Libre',1,0,'tableta'),
 (2,'P2','MEDICAMENTO','Psicotropico',3,0,'tableta'),
 (3,'P3','MEDICAMENTO','Insulina',1,1,'frasco'),
 (4,'P4','MEDICAMENTO','Estupefaciente',4,0,'ampolla'),
 (5,'P5','MEDICAMENTO','Otro libre',1,0,'tableta');
INSERT INTO presentacion(id,producto_id,nombre,factor,se_compra) VALUES
 (1,1,'Tableta',1,0),(2,1,'Caja x10',10,1),(3,2,'Tableta',1,0),(4,3,'Frasco',1,1),(5,4,'Ampolla',1,1),(6,5,'Tableta',1,1);
INSERT INTO precio_presentacion(id,presentacion_id,precio_centavos,vigente_desde,usuario_id) VALUES
 (1,1,150,'2026-01-01 00:00:00',1),(2,2,3000,'2026-01-01 00:00:00',1);
INSERT INTO ubicacion(id,nombre,permite_venta,tipo) VALUES (1,'Mostrador',1,'GENERAL'),(2,'Cuarentena',0,'CUARENTENA'),(3,'Destruccion',0,'DESTRUCCION');
INSERT INTO proveedor(id,nombre,nit) VALUES (1,'Drogueria A','1001'),(2,'Drogueria B','1002');
INSERT INTO punto_venta(id,nombre) VALUES (1,'Caja 1');
INSERT INTO turno_caja(id,punto_venta_id,usuario_id,apertura_centavos) VALUES (1,1,1,10000);
""")

fallos = 0
def check(nombre, ok):
    global fallos
    fallos += not ok
    print(("OK   " if ok else "FALLA"), nombre)

def problemas(cid):
    return sorted({r[0] for r in db.execute("SELECT problema FROM v_compra_descuadre WHERE compra_id=?", (cid,))})

def prob_dev(did):
    return sorted({r[0] for r in db.execute("SELECT problema FROM v_devprov_descuadre WHERE devolucion_id=?", (did,))})

def escenario(nombre, fn, error=None, problemas_esperados=None, tipo="compra"):
    db.execute("SAVEPOINT t")
    try:
        try:
            r = fn()
            if error:
                check(f"{nombre} (debía rechazarse)", False)
            elif problemas_esperados is not None:
                got = problemas(r) if tipo == "compra" else prob_dev(r)
                check(f"{nombre} -> {got}", got == sorted(problemas_esperados))
            else:
                check(nombre, True)
        except sqlite3.DatabaseError as e:
            check(f"{nombre} -> {str(e)[:110]}", bool(error) and error.lower() in str(e).lower())
    finally:
        db.execute("ROLLBACK TO t"); db.execute("RELEASE t")

# ---- ayudantes de datos
def lote(lid, prod, numero, venc="2027-12-31"):
    db.execute("INSERT INTO lote(id,producto_id,numero,fecha_vencimiento) VALUES (?,?,?,?)", (lid, prod, numero, venc))

def compra(cid, total, *, prov=1, doc="F-1", tipo="FACTURA", aut="CUF-1", fecha="2026-12-01", cond="CONTADO", hasta=None):
    db.execute("INSERT INTO compra(id,proveedor_id,doc_tipo,doc_numero,doc_autorizacion,doc_fecha,total_documento_centavos,condicion,pagar_hasta,creado_por)"
               " VALUES (?,?,?,?,?,?,?,?,?,1)", (cid, prov, tipo, doc, aut, fecha, total, cond, hasta))

def linea(did, cid, n, prod, pres, factor, cant, bruto, *, bonif=0, desc=0, aut_item=None, temp=None, excep=None):
    db.execute("INSERT INTO compra_detalle(id,compra_id,linea,producto_id,presentacion_id,factor,cantidad_presentacion,bonificacion_presentacion,"
               "cantidad_base,costo_bruto_centavos,descuento_centavos,costo_neto_centavos,autorizacion_item_id,temperatura_dc,"
               "excepcion_usuario_id,excepcion_motivo) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
               (did, cid, n, prod, pres, factor, cant, bonif, (cant + bonif) * factor, bruto, desc, bruto - desc, aut_item, temp,
                3 if excep else None, excep))

def recibir(did, lid, ubic, cant, costo, mid, *, fecha=FECHA, asiento=None, doc="AUT-1"):
    db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,costo_total_centavos,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora)"
               " VALUES (?,?,?,'COMPRA',?,?,'COMPRA_DETALLE',?,?,1,?)", (mid, lid, ubic, cant, costo, did, f"mc{mid}", fecha))
    db.execute("INSERT INTO compra_detalle_lote(compra_detalle_id,lote_id,ubicacion_id,cantidad_base,costo_centavos,movimiento_stock_id)"
               " VALUES (?,?,?,?,?,?)", (did, lid, ubic, cant, costo, mid))
    if asiento:
        asiento_libro("INGRESO", asiento[0], asiento[1], lid, cant, mid, doc=doc)

def asiento_libro(tipo, prod, libro, lid, cant, mid, *, doc=None, fecha=FECHA):
    n = db.execute("SELECT coalesce(max(numero),0) FROM asiento_libro WHERE libro=?", (libro,)).fetchone()[0]
    s = db.execute("SELECT coalesce((SELECT saldo_base FROM asiento_libro WHERE libro=? AND producto_id=? ORDER BY id DESC LIMIT 1),0)", (libro, prod)).fetchone()[0]
    db.execute("INSERT INTO asiento_libro(libro,numero,fecha_hora,tipo,producto_id,lote_id,cantidad_base,saldo_base,movimiento_stock_id,documento_referencia,usuario_id)"
               " VALUES (?,?,?,?,?,?,?,?,?,?,1)", (libro, n + 1, fecha, tipo, prod, lid, cant, s + cant, mid, doc))

def confirmar(cid, en=FECHA):
    db.execute("UPDATE compra SET estado='CONFIRMADA', confirmado_por=1, confirmado_en=? WHERE id=?", (en, cid))
    return cid

def autorizacion(aid, *, emisor="SEDES", numero="A-1", hasta=None, prov=None, items=((2, 100),), user=2):
    db.execute("INSERT INTO autorizacion_ingreso(id,emisor,numero,fecha_emision,vigente_hasta,proveedor_id,registrado_por) VALUES (?,?,?,?,?,?,?)",
               (aid, emisor, numero, "2026-11-20", hasta, prov, user))
    for k, (prod, cant) in enumerate(items):
        db.execute("INSERT INTO autorizacion_ingreso_item(id,autorizacion_id,producto_id,cantidad_base) VALUES (?,?,?,?)", (aid * 10 + k, aid, prod, cant))

def scalar(sql, *a):
    return db.execute(sql, a).fetchone()[0]

# ====================================================================== configuración
print("--- configuración")
escenario("cambiar la configuración sin indicar quién", lambda: db.execute("UPDATE config_compra SET vida_util_minima_dias=90"), "indica quién")
escenario("cambiar la configuración indicando quién", lambda: db.execute("UPDATE config_compra SET vida_util_minima_dias=90, modificado_por=2, modificado_en=?", (FECHA,)))
escenario("segunda fila de configuración", lambda: db.execute("INSERT INTO config_compra(id) VALUES (2)"), "check")
escenario("rango de frío invertido", lambda: db.execute("UPDATE config_compra SET frio_min_dc=90, modificado_por=2, modificado_en=?", (FECHA,)), "check")
escenario("eliminar la configuración", lambda: db.execute("DELETE FROM config_compra"), "no se elimina")

# ====================================================================== autorizaciones
print("--- autorización de ingreso")
escenario("autorización registrada por quien no es regente", lambda: autorizacion(1, user=1), "regente")
escenario("autorización registrada por el regente", lambda: autorizacion(1))
escenario("autorización duplicada del mismo emisor", lambda: (autorizacion(1), autorizacion(2)), "unique")
escenario("renglón de un producto sin libro", lambda: autorizacion(1, items=((1, 10),)), "libro de control")
escenario("renglón repetido para el mismo producto", lambda: autorizacion(1, items=((2, 10), (2, 20))), "unique")
escenario("vigencia anterior a la emisión", lambda: autorizacion(1, hasta="2026-11-01"), "check")
escenario("cambiar el número de una autorización", lambda: (autorizacion(1), db.execute("UPDATE autorizacion_ingreso SET numero='X' WHERE id=1")), "no se modifica")
escenario("anular una autorización sin uso", lambda: (autorizacion(1), db.execute("UPDATE autorizacion_ingreso SET estado='ANULADA' WHERE id=1")))
escenario("reactivar una autorización anulada", lambda: (autorizacion(1), db.execute("UPDATE autorizacion_ingreso SET estado='ANULADA' WHERE id=1"),
          db.execute("UPDATE autorizacion_ingreso SET estado='VIGENTE' WHERE id=1")), "no se modifica")
escenario("agregar un renglón a una autorización anulada", lambda: (autorizacion(1, items=((2, 10),)), db.execute("UPDATE autorizacion_ingreso SET estado='ANULADA' WHERE id=1"),
          db.execute("INSERT INTO autorizacion_ingreso_item(autorizacion_id,producto_id,cantidad_base) VALUES (1,4,5)")), "anulada")
escenario("eliminar un renglón", lambda: (autorizacion(1), db.execute("DELETE FROM autorizacion_ingreso_item WHERE id=10")), "no se eliminan")

# ====================================================================== compra: cabecera y líneas
print("--- cabecera y líneas")
escenario("factura sin autorización o CUF", lambda: compra(1, 0, aut=None), "check")
escenario("nota de entrega sin CUF", lambda: compra(1, 0, tipo="NOTA_ENTREGA", aut=None))
escenario("crédito sin fecha de pago", lambda: compra(1, 0, cond="CREDITO"), "check")
escenario("documento duplicado del mismo proveedor", lambda: (compra(1, 0), compra(2, 0)), "unique")
escenario("mismo número de otro proveedor", lambda: (compra(1, 0), compra(2, 0, prov=2)))
escenario("reusar el documento de una compra cancelada", lambda: (compra(1, 0), db.execute("UPDATE compra SET estado='CANCELADA' WHERE id=1"), compra(2, 0)))
escenario("confirmada sin quién ni cuándo", lambda: (compra(1, 0), db.execute("UPDATE compra SET estado='CONFIRMADA' WHERE id=1")), "check")
escenario("neto distinto de bruto menos descuento", lambda: (compra(1, 0), db.execute(
    "INSERT INTO compra_detalle(compra_id,linea,producto_id,presentacion_id,factor,cantidad_presentacion,cantidad_base,costo_bruto_centavos,descuento_centavos,costo_neto_centavos)"
    " VALUES (1,1,1,2,10,1,10,1000,100,1000)")), "check")
escenario("cantidad base distinta de (comprada + bonificada) x factor", lambda: (compra(1, 0), db.execute(
    "INSERT INTO compra_detalle(compra_id,linea,producto_id,presentacion_id,factor,cantidad_presentacion,bonificacion_presentacion,cantidad_base,costo_bruto_centavos,costo_neto_centavos)"
    " VALUES (1,1,1,2,10,2,1,20,1000,1000)")), "check")
escenario("descuento mayor que el bruto", lambda: (compra(1, 0), db.execute(
    "INSERT INTO compra_detalle(compra_id,linea,producto_id,presentacion_id,factor,cantidad_presentacion,cantidad_base,costo_bruto_centavos,descuento_centavos,costo_neto_centavos)"
    " VALUES (1,1,1,2,10,1,10,1000,1500,0)")), "check")
escenario("presentación de otro producto", lambda: (compra(1, 0), linea(1, 1, 1, 1, 4, 1, 1, 100)), "inválida")
escenario("factor distinto al de la presentación", lambda: (compra(1, 0), linea(1, 1, 1, 1, 2, 5, 1, 100)), "inválida")
escenario("autorización de otro producto", lambda: (autorizacion(1, items=((2, 10),)), compra(1, 0), linea(1, 1, 1, 1, 2, 10, 1, 100, aut_item=10)), "inválida")
escenario("excepción sin motivo", lambda: (compra(1, 0), db.execute(
    "INSERT INTO compra_detalle(compra_id,linea,producto_id,presentacion_id,factor,cantidad_presentacion,cantidad_base,costo_bruto_centavos,costo_neto_centavos,excepcion_usuario_id)"
    " VALUES (1,1,1,2,10,1,10,100,100,3)")), "check")
escenario("línea repetida", lambda: (compra(1, 0), linea(1, 1, 1, 1, 2, 10, 1, 100), linea(2, 1, 1, 1, 2, 10, 1, 100)), "unique")

# ====================================================================== recepción y confirmación
print("--- recepción y confirmación")
def compra_base(cid=1, total=5700, doc="F-1", **kw):
    """2 cajas + 1 de bonificación = 30 tabletas; bruto 6000, descuento 300, neto 5700; lotes 20 y 10."""
    compra(cid, total, doc=doc, **kw)
    linea(cid * 10, cid, 1, 1, 2, 10, 2, 6000, bonif=1, desc=300)
    lote(cid * 10 + 1, 1, f"A{cid}"); lote(cid * 10 + 2, 1, f"B{cid}")
    recibir(cid * 10, cid * 10 + 1, 1, 20, 3800, cid * 100 + 1)
    recibir(cid * 10, cid * 10 + 2, 1, 10, 1900, cid * 100 + 2)
    return cid

escenario("compra completa", lambda: confirmar(compra_base()), problemas_esperados=[])
escenario("compra confirmada: stock por lote", lambda: (confirmar(compra_base()),
          check("   stock lote A = 20 y lote B = 10", (scalar("SELECT cantidad FROM existencia WHERE lote_id=11"), scalar("SELECT cantidad FROM existencia WHERE lote_id=12")) == (20, 10)))[0], problemas_esperados=[])
escenario("compra confirmada: último costo del proveedor", lambda: (confirmar(compra_base()),
          check("   ultimo costo = 1900 por caja", db.execute("SELECT ultimo_costo_centavos, presentacion_id, ultimo_costo_fecha FROM producto_proveedor WHERE producto_id=1 AND proveedor_id=1").fetchone() == (1900, 2, "2026-12-01")))[0], problemas_esperados=[])
escenario("costo del lote derivado", lambda: (confirmar(compra_base()),
          check("   costo unitario del lote A = 190 centavos", db.execute("SELECT cantidad_ingresada, costo_total_centavos, costo_unitario_centavos FROM v_costo_lote WHERE lote_id=11").fetchone() == (20, 3800, 190.0)))[0], problemas_esperados=[])
escenario("total del documento distinto de la suma", lambda: confirmar(compra_base(total=5800)), problemas_esperados=["TOTAL_DOCUMENTO_NO_COINCIDE"])
escenario("confirmada sin líneas", lambda: (compra(1, 0), confirmar(1))[1], problemas_esperados=["SIN_LINEAS"])
escenario("fecha del documento posterior a la recepción", lambda: confirmar(compra_base(fecha="2026-12-05")), problemas_esperados=["FECHA_DOCUMENTO_FUTURA"])

def parcial(cant_a, costo_a):
    compra(1, 5700)
    linea(10, 1, 1, 1, 2, 10, 2, 6000, bonif=1, desc=300)
    lote(11, 1, "A1"); lote(12, 1, "B1")
    recibir(10, 11, 1, cant_a, costo_a, 101)
    recibir(10, 12, 1, 10, 1900, 102)
    return confirmar(1)
escenario("lotes que no suman la cantidad", lambda: parcial(15, 3800), problemas_esperados=["LOTES_NO_COINCIDEN_CON_LA_CANTIDAD"])
escenario("lotes cuyo costo no suma el neto", lambda: parcial(20, 3000), problemas_esperados=["COSTO_DE_LOTES_NO_COINCIDE"])

escenario("lote vencido", lambda: (compra(1, 100), linea(10, 1, 1, 1, 2, 10, 1, 100), lote(11, 1, "V", "2026-11-30"), recibir(10, 11, 1, 10, 100, 101)), "vencido")
escenario("lote de otro producto", lambda: (compra(1, 100), linea(10, 1, 1, 1, 2, 10, 1, 100), lote(11, 5, "X"), recibir(10, 11, 1, 10, 100, 101)), "no coincide")
escenario("movimiento con costo distinto", lambda: (compra(1, 100), linea(10, 1, 1, 1, 2, 10, 1, 100), lote(11, 1, "X"),
          db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,costo_total_centavos,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora) VALUES (101,11,1,'COMPRA',10,90,'COMPRA_DETALLE',10,'m',1,?)", (FECHA,)),
          db.execute("INSERT INTO compra_detalle_lote(compra_detalle_id,lote_id,ubicacion_id,cantidad_base,costo_centavos,movimiento_stock_id) VALUES (10,11,1,10,100,101)")), "no coincide")
escenario("movimiento que no es una compra", lambda: (compra(1, 100), linea(10, 1, 1, 1, 2, 10, 1, 100), lote(11, 1, "X"),
          db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,costo_total_centavos,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora) VALUES (101,11,1,'SALDO_INICIAL',10,100,'COMPRA_DETALLE',10,'m',1,?)", (FECHA,)),
          db.execute("INSERT INTO compra_detalle_lote(compra_detalle_id,lote_id,ubicacion_id,cantidad_base,costo_centavos,movimiento_stock_id) VALUES (10,11,1,10,100,101)")), "no coincide")
escenario("recibir en una compra ya confirmada", lambda: (confirmar(compra_base()), lote(20, 1, "Z"), recibir(10, 20, 1, 1, 0, 150)), "no coincide")
escenario("agregar línea a una compra confirmada", lambda: (confirmar(compra_base()), linea(99, 1, 2, 1, 2, 10, 1, 100)), "inválida")
escenario("editar una línea confirmada", lambda: (confirmar(compra_base()), db.execute("UPDATE compra_detalle SET costo_bruto_centavos=1 WHERE id=10")), "no se modifica")
escenario("eliminar una línea confirmada", lambda: (confirmar(compra_base()), db.execute("DELETE FROM compra_detalle WHERE id=10")), "no se elimina")
escenario("editar una compra confirmada", lambda: (confirmar(compra_base()), db.execute("UPDATE compra SET total_documento_centavos=1 WHERE id=1")), "no se modifica")
escenario("cancelar una compra con mercadería", lambda: (compra_base(), db.execute("UPDATE compra SET estado='CANCELADA' WHERE id=1")), "ya recibió")
escenario("cancelar un borrador", lambda: (compra(1, 0), db.execute("UPDATE compra SET estado='CANCELADA' WHERE id=1")))
escenario("eliminar una compra", lambda: (compra(1, 0), db.execute("DELETE FROM compra WHERE id=1")), "no se eliminan")
escenario("editar la recepción por lote", lambda: (compra_base(), db.execute("UPDATE compra_detalle_lote SET cantidad_base=1")), "no se edita")

print("--- último costo y variación")
def segunda(precio_bruto, *, fecha="2026-12-01", excep=None, cid=2, doc="F-2"):
    compra(cid, precio_bruto, doc=doc, fecha=fecha)
    linea(cid * 10, cid, 1, 1, 2, 10, 1, precio_bruto, excep=excep)
    lote(cid * 10 + 1, 1, f"C{cid}")
    recibir(cid * 10, cid * 10 + 1, 1, 10, precio_bruto, cid * 100 + 1)
    return cid
def con_primera(fn):
    def _():
        confirmar(compra_base())
        return fn()
    return _
def ref_copiado():
    confirmar(compra_base()); segunda(2000)
    return scalar("SELECT costo_ref_centavos FROM compra_detalle WHERE id=20")
db.execute("SAVEPOINT t"); check("la línea copia el último costo (1900)", ref_copiado() == 1900); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
escenario("costo dentro de la tolerancia (+5 %)", con_primera(lambda: confirmar(segunda(2000))), problemas_esperados=[])
escenario("costo +58 % fuera de la tolerancia", con_primera(lambda: confirmar(segunda(3000))), problemas_esperados=["COSTO_FUERA_DE_TOLERANCIA"])
escenario("costo -50 % fuera de la tolerancia", con_primera(lambda: confirmar(segunda(950))), problemas_esperados=["COSTO_FUERA_DE_TOLERANCIA"])
escenario("salto de costo con excepción autorizada", con_primera(lambda: confirmar(segunda(3000, excep="oferta del proveedor"))), problemas_esperados=[])
def ultimo_posterior():
    confirmar(compra_base()); confirmar(segunda(3000, fecha="2026-12-02", excep="alza"), "2026-12-02 15:00:00")
    return db.execute("SELECT ultimo_costo_centavos, ultimo_costo_fecha FROM producto_proveedor WHERE producto_id=1 AND proveedor_id=1").fetchone()
db.execute("SAVEPOINT t"); check("compra posterior actualiza el último costo", ultimo_posterior() == (3000, "2026-12-02")); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
def ultimo_anterior():
    confirmar(compra_base()); confirmar(segunda(3000, fecha="2026-11-01", excep="reingreso tardío"))
    return db.execute("SELECT ultimo_costo_centavos, ultimo_costo_fecha FROM producto_proveedor WHERE producto_id=1 AND proveedor_id=1").fetchone()
db.execute("SAVEPOINT t"); check("compra con fecha anterior no reemplaza el último costo", ultimo_anterior() == (1900, "2026-12-01")); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
def solo_bonificacion():
    compra(1, 0)
    db.execute("INSERT INTO compra_detalle(id,compra_id,linea,producto_id,presentacion_id,factor,cantidad_presentacion,bonificacion_presentacion,cantidad_base,costo_bruto_centavos,costo_neto_centavos) VALUES (10,1,1,1,2,10,1,0,10,0,0)")
    lote(11, 1, "G"); recibir(10, 11, 1, 10, 0, 101)
    return confirmar(1)
escenario("línea sin costo (muestra gratis) no genera último costo", solo_bonificacion, problemas_esperados=[])

print("--- vida útil mínima y lote vencido")
def vida_corta(excep=None):
    db.execute("UPDATE config_compra SET vida_util_minima_dias=90, modificado_por=2, modificado_en=?", (FECHA,))
    compra(1, 100); linea(10, 1, 1, 1, 2, 10, 1, 100, excep=excep)
    lote(11, 1, "C", "2027-01-15"); recibir(10, 11, 1, 10, 100, 101)
    return confirmar(1)
escenario("vence en 45 días con mínimo de 90", lambda: vida_corta(), problemas_esperados=["VIDA_UTIL_INSUFICIENTE"])
escenario("vida corta con excepción autorizada", lambda: vida_corta("campaña de rotación"), problemas_esperados=[])
def vida_justa():
    db.execute("UPDATE config_compra SET vida_util_minima_dias=90, modificado_por=2, modificado_en=?", (FECHA,))
    compra(1, 100); linea(10, 1, 1, 1, 2, 10, 1, 100)
    lote(11, 1, "C", "2027-03-01"); recibir(10, 11, 1, 10, 100, 101)   # 2026-12-01 + 90 días = 2027-03-01
    return confirmar(1)
escenario("vence justo al cumplir el mínimo", vida_justa, problemas_esperados=[])

# ====================================================================== controlados
print("--- controlados: autorización y libro")
def ctrl(*, aut=True, asiento=True, cant=40, hasta=None, prov_aut=None, auth_qty=100, prov=1, ubic=1):
    if aut:
        autorizacion(1, hasta=hasta, prov=prov_aut, items=((2, auth_qty),))
    compra(1, 4000, prov=prov)
    linea(10, 1, 1, 2, 3, 1, cant, 4000, aut_item=10 if aut else None)
    lote(11, 2, "PS1")
    recibir(10, 11, ubic, cant, 4000, 101, asiento=(2, "PSICOTROPICOS") if asiento else None)
    return confirmar(1)
escenario("psicotrópico con autorización y libro", lambda: ctrl(), problemas_esperados=[])
escenario("psicotrópico sin autorización", lambda: ctrl(aut=False), problemas_esperados=["AUTORIZACION_FALTANTE"])
escenario("psicotrópico sin asiento en el libro", lambda: ctrl(asiento=False), problemas_esperados=["LIBRO_FALTANTE"])
escenario("autorización vencida", lambda: ctrl(hasta="2026-11-25"), problemas_esperados=["AUTORIZACION_VENCIDA"])
escenario("autorización vigente el último día", lambda: ctrl(hasta="2026-12-01"), problemas_esperados=[])
escenario("autorización de otro proveedor", lambda: ctrl(prov_aut=2), problemas_esperados=["AUTORIZACION_DE_OTRO_PROVEEDOR"])
escenario("autorización exacta del proveedor", lambda: ctrl(prov_aut=1), problemas_esperados=[])
escenario("recibido más de lo autorizado", lambda: ctrl(auth_qty=30), problemas_esperados=["AUTORIZACION_EXCEDIDA"])
escenario("recibido exactamente lo autorizado", lambda: ctrl(auth_qty=40), problemas_esperados=[])
def dos_compras_una_autorizacion():
    ctrl(auth_qty=60)
    compra(2, 3000, doc="F-2")
    linea(20, 2, 1, 2, 3, 1, 30, 3000, aut_item=10)
    lote(21, 2, "PS2"); recibir(20, 21, 1, 30, 3000, 201, asiento=(2, "PSICOTROPICOS"))
    return confirmar(2)
escenario("segunda compra que agota la autorización", dos_compras_una_autorizacion, problemas_esperados=["AUTORIZACION_EXCEDIDA"])
escenario("anular una autorización que ya respalda una compra", lambda: (ctrl(), db.execute("UPDATE autorizacion_ingreso SET estado='ANULADA' WHERE id=1")), "respalda una compra")
escenario("línea con autorización anulada", lambda: (autorizacion(1), db.execute("UPDATE autorizacion_ingreso SET estado='ANULADA' WHERE id=1"), compra(1, 0), linea(10, 1, 1, 2, 3, 1, 1, 100, aut_item=10)), "inválida")
def libro_sin_ingreso_manual():
    ctrl(asiento=False)
    return scalar("SELECT count(*) FROM v_libro_descuadre WHERE problema='MOVIMIENTO_SIN_ASIENTO'")
db.execute("SAVEPOINT t"); check("v_libro_descuadre también señala la entrada sin asiento", libro_sin_ingreso_manual() == 1); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")

print("--- cadena de frío")
def frio(temp, ubic=1):
    compra(1, 900); linea(10, 1, 1, 3, 4, 1, 1, 900, temp=temp)
    lote(11, 3, "F1"); recibir(10, 11, ubic, 1, 900, 101)
    return confirmar(1)
escenario("insulina sin temperatura registrada", lambda: frio(None), problemas_esperados=["TEMPERATURA_FALTANTE"])
escenario("insulina a 5,0 °C en mostrador", lambda: frio(50), problemas_esperados=[])
escenario("insulina a 2,0 °C (límite inferior)", lambda: frio(20), problemas_esperados=[])
escenario("insulina a 8,0 °C (límite superior)", lambda: frio(80), problemas_esperados=[])
escenario("insulina a 12,0 °C en mostrador", lambda: frio(120), problemas_esperados=["FRIO_FUERA_DE_RANGO_EN_UBICACION_GENERAL"])
escenario("insulina a 1,0 °C en mostrador", lambda: frio(10), problemas_esperados=["FRIO_FUERA_DE_RANGO_EN_UBICACION_GENERAL"])
escenario("insulina a 12,0 °C recibida en cuarentena", lambda: frio(120, ubic=2), problemas_esperados=[])

# ====================================================================== pagos
print("--- pagos al proveedor")
def pagar(compra_id, monto, medio, *, ref=None, caja=None):
    db.execute("INSERT INTO pago_proveedor(compra_id,monto_centavos,medio_pago_id,referencia,movimiento_caja_id,usuario_id) VALUES (?,?,?,?,?,1)",
               (compra_id, monto, medio, ref, caja))
def retiro(monto, tipo="RETIRO"):
    db.execute("INSERT INTO movimiento_caja(turno_id,tipo,monto_centavos,motivo,usuario_id) VALUES (1,?,?,'pago a proveedor',1)", (tipo, monto))
    return scalar("SELECT max(id) FROM movimiento_caja")
EF, TA, QR, TR = [scalar("SELECT id FROM medio_pago WHERE codigo=?", c) for c in ("EFECTIVO", "TARJETA", "QR", "TRANSFERENCIA")]
escenario("pagar una compra en borrador", lambda: (compra_base(), pagar(1, 100, TR, ref="T1")), "confirmada")
escenario("efectivo sin retiro de caja", lambda: (confirmar(compra_base()), pagar(1, 1000, EF)), "efectivo")
escenario("efectivo con retiro de otro monto", lambda: (confirmar(compra_base()), pagar(1, 1000, EF, caja=retiro(900))), "efectivo")
escenario("efectivo con retiro de caja por el mismo monto", lambda: (confirmar(compra_base()), pagar(1, 1000, EF, caja=retiro(1000))))
escenario("efectivo con un ingreso de caja", lambda: (confirmar(compra_base()), pagar(1, 1000, EF, caja=retiro(1000, "INGRESO"))), "efectivo")
escenario("tarjeta sin referencia", lambda: (confirmar(compra_base()), pagar(1, 1000, TA)), "referencia")
escenario("transferencia con referencia", lambda: (confirmar(compra_base()), pagar(1, 1000, TR, ref="T-77")))
escenario("transferencia atada a la caja", lambda: (confirmar(compra_base()), pagar(1, 1000, TR, ref="T-77", caja=retiro(1000))), "efectivo")
escenario("pago mayor que el saldo", lambda: (confirmar(compra_base()), pagar(1, 5701, TR, ref="T")), "supera el saldo")
escenario("pago exacto del saldo en dos partes", lambda: (confirmar(compra_base()), pagar(1, 3000, TR, ref="T1"), pagar(1, 2700, TR, ref="T2")))
escenario("segundo pago que excede", lambda: (confirmar(compra_base()), pagar(1, 3000, TR, ref="T1"), pagar(1, 2701, TR, ref="T2")), "supera el saldo")
escenario("editar un pago", lambda: (confirmar(compra_base()), pagar(1, 100, TR, ref="T"), db.execute("UPDATE pago_proveedor SET monto_centavos=1")), "no se editan")
escenario("eliminar un pago", lambda: (confirmar(compra_base()), pagar(1, 100, TR, ref="T"), db.execute("DELETE FROM pago_proveedor")), "no se eliminan")
def situacion(**kw):
    confirmar(compra_base(**kw))
    return scalar("SELECT situacion FROM v_compra_saldo WHERE compra_id=1")
db.execute("SAVEPOINT t"); check("compra al contado sin pagar", situacion() == "CONTADO_SIN_PAGAR"); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
db.execute("SAVEPOINT t"); check("crédito dentro del plazo", situacion(cond="CREDITO", hasta="2999-01-01") == "POR_PAGAR"); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
db.execute("SAVEPOINT t"); check("crédito vencido", situacion(cond="CREDITO", hasta="2000-01-01") == "VENCIDA"); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
def pagada():
    confirmar(compra_base()); pagar(1, 5700, TR, ref="T")
    return db.execute("SELECT situacion, saldo_centavos FROM v_compra_saldo WHERE compra_id=1").fetchone()
db.execute("SAVEPOINT t"); check("compra pagada completa", pagada() == ("PAGADA", 0)); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
db.execute("SAVEPOINT t"); check("una compra en borrador no tiene situación de pago", (compra_base(), scalar("SELECT situacion FROM v_compra_saldo WHERE compra_id=1"))[1] is None); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")

# ====================================================================== devoluciones al proveedor
print("--- devoluciones al proveedor")
def devolucion(did, *, prov=1, compra_id=1, motivo="DANADO", doc="NC-1", credito=0):
    db.execute("INSERT INTO devolucion_proveedor(id,proveedor_id,compra_id,motivo,documento,credito_centavos,usuario_id) VALUES (?,?,?,?,?,?,1)",
               (did, prov, compra_id, motivo, doc, credito))
def devolver_lote(did, lid, cant, mid, *, ubic=1):
    db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora) VALUES (?,?,?,'DEVOLUCION_PROVEEDOR',?,'DEVOLUCION_PROVEEDOR',?,?,1,?)",
               (mid, lid, ubic, -cant, did, f"md{mid}", FECHA))
    db.execute("INSERT INTO devolucion_proveedor_lote(devolucion_id,lote_id,ubicacion_id,cantidad_base,movimiento_stock_id) VALUES (?,?,?,?,?)", (did, lid, ubic, cant, mid))
def confirmar_dev(did):
    db.execute("UPDATE devolucion_proveedor SET estado='CONFIRMADA', confirmado_en=? WHERE id=?", (FECHA, did)); return did

escenario("devolución con crédito, parcial", lambda: (confirmar(compra_base()), devolucion(1, credito=500), devolver_lote(1, 11, 5, 901), confirmar_dev(1))[3], problemas_esperados=[], tipo="dev")
escenario("el crédito reduce el saldo de la compra", lambda: (confirmar(compra_base()), devolucion(1, credito=500), devolver_lote(1, 11, 5, 901), confirmar_dev(1),
          check("   saldo 5700 - 500 = 5200", scalar("SELECT saldo_centavos FROM v_compra_saldo WHERE compra_id=1") == 5200))[3], problemas_esperados=[], tipo="dev")
escenario("un crédito en borrador no reduce el saldo", lambda: (confirmar(compra_base()), devolucion(1, credito=500), devolver_lote(1, 11, 5, 901),
          check("   saldo sigue en 5700", scalar("SELECT saldo_centavos FROM v_compra_saldo WHERE compra_id=1") == 5700))[0])
escenario("crédito sin compra indicada", lambda: (confirmar(compra_base()), devolucion(1, compra_id=None, credito=500)), "check")
escenario("devolución sin compra, solo mercadería", lambda: (confirmar(compra_base()), devolucion(1, compra_id=None), devolver_lote(1, 11, 5, 901), confirmar_dev(1))[3], problemas_esperados=[], tipo="dev")
escenario("compra de otro proveedor", lambda: (confirmar(compra_base()), devolucion(1, prov=2)), "otro proveedor")
escenario("lote que ese proveedor no entregó", lambda: (confirmar(compra_base()), lote(50, 1, "AJENO"),
          db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (800,50,1,'SALDO_INICIAL',10,'si',1,?)", (FECHA,)),
          devolucion(1, compra_id=None), devolver_lote(1, 50, 5, 901)), "no se recibió")
escenario("lote de otra compra del mismo proveedor, indicando la compra", lambda: (confirmar(compra_base()), confirmar(segunda(2000)), devolucion(1, compra_id=1), devolver_lote(1, 21, 1, 901)), "no se recibió")
def exceder():
    confirmar(compra_base())
    # el lote A1 (id 11) vuelve a ingresar en otra compra: hay stock de sobra, pero la compra 1 solo recibió 20
    compra(2, 500, doc="F-2"); linea(20, 2, 1, 1, 2, 10, 1, 500); recibir(20, 11, 1, 10, 500, 201); confirmar(2)
    devolucion(1, compra_id=1); devolver_lote(1, 11, 21, 901)
escenario("devolver más de lo recibido en la compra", exceder, "más de lo recibido")
def exceder_acumulado():
    confirmar(compra_base())
    compra(2, 500, doc="F-2"); linea(20, 2, 1, 1, 2, 10, 1, 500); recibir(20, 11, 1, 10, 500, 201); confirmar(2)
    devolucion(1, compra_id=1); devolver_lote(1, 11, 15, 901); confirmar_dev(1)
    devolucion(2, compra_id=1); devolver_lote(2, 11, 6, 902)
escenario("segunda devolución que excede lo recibido", exceder_acumulado, "más de lo recibido")
escenario("devolver más del stock existente", lambda: (confirmar(compra_base()), devolucion(1, compra_id=None), devolver_lote(1, 11, 21, 901)), "cantidad >= 0")
escenario("movimiento de devolución con cantidad distinta", lambda: (confirmar(compra_base()), devolucion(1), db.execute(
    "INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora) VALUES (901,11,1,'DEVOLUCION_PROVEEDOR',-4,'DEVOLUCION_PROVEEDOR',1,'x',1,?)", (FECHA,)),
    db.execute("INSERT INTO devolucion_proveedor_lote(devolucion_id,lote_id,ubicacion_id,cantidad_base,movimiento_stock_id) VALUES (1,11,1,5,901)")), "no coincide")
escenario("crédito mayor que el saldo de la compra", lambda: (confirmar(compra_base()), devolucion(1, credito=6000), devolver_lote(1, 11, 5, 901), confirmar_dev(1))[3], problemas_esperados=["CREDITO_SUPERA_EL_SALDO"], tipo="dev")
escenario("devolución confirmada sin lotes", lambda: (confirmar(compra_base()), devolucion(1), confirmar_dev(1))[2], problemas_esperados=["SIN_LOTES"], tipo="dev")
escenario("cancelar una devolución que ya movió stock", lambda: (confirmar(compra_base()), devolucion(1), devolver_lote(1, 11, 5, 901), db.execute("UPDATE devolucion_proveedor SET estado='CANCELADA' WHERE id=1")), "ya movió stock")
escenario("cancelar una devolución vacía", lambda: (confirmar(compra_base()), devolucion(1), db.execute("UPDATE devolucion_proveedor SET estado='CANCELADA' WHERE id=1")))
escenario("editar una devolución confirmada", lambda: (confirmar(compra_base()), devolucion(1), devolver_lote(1, 11, 5, 901), confirmar_dev(1), db.execute("UPDATE devolucion_proveedor SET documento='Y' WHERE id=1")), "no se modifica")
escenario("eliminar una devolución", lambda: (confirmar(compra_base()), devolucion(1), db.execute("DELETE FROM devolucion_proveedor WHERE id=1")), "no se eliminan")
escenario("motivo inválido", lambda: (confirmar(compra_base()), devolucion(1, motivo="CAPRICHO")), "check")
escenario("devolución sin documento", lambda: (confirmar(compra_base()), devolucion(1, doc=" ")), "check")

def dev_controlado(con_asiento):
    ctrl()
    devolucion(1, compra_id=1, motivo="RETIRO_SANITARIO", doc="ACTA-9")
    devolver_lote(1, 11, 10, 901)
    if con_asiento:
        asiento_libro("DEVOLUCION_PROVEEDOR", 2, "PSICOTROPICOS", 11, -10, 901, doc="ACTA-9")
    return confirmar_dev(1)
escenario("devolución de psicotrópico con asiento", lambda: dev_controlado(True), problemas_esperados=[], tipo="dev")
escenario("devolución de psicotrópico sin asiento", lambda: dev_controlado(False), problemas_esperados=["LIBRO_FALTANTE"], tipo="dev")
escenario("psicotrópico en cuarentena solo sale por devolución al proveedor", lambda: (ctrl(ubic=2), devolucion(1, compra_id=1), devolver_lote(1, 11, 10, 901, ubic=2)))

# ====================================================================== vistas de apoyo
print("--- vistas de apoyo")
def ingreso_huerfano():
    lote(60, 5, "H"); db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (700,60,1,'COMPRA',5,'h',1,?)", (FECHA,))
    confirmar(compra_base())
    return [r[0] for r in db.execute("SELECT movimiento_stock_id FROM v_ingreso_sin_compra")]
db.execute("SAVEPOINT t"); check("v_ingreso_sin_compra lista solo el ingreso sin línea", ingreso_huerfano() == [700]); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
def sin_costo():
    lote(60, 5, "H"); db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (700,60,1,'COMPRA',5,'h',1,?)", (FECHA,))
    confirmar(compra_base())
    return [r[0] for r in db.execute("SELECT lote_id FROM v_lote_sin_costo")]
db.execute("SAVEPOINT t"); check("v_lote_sin_costo lista solo el lote sin costo", sin_costo() == [60]); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
def costo_venta():
    confirmar(compra_base())
    db.execute("INSERT INTO venta(id,punto_venta_id,numero,turno_id,usuario_id,fecha_hora,fecha_local,bruto_centavos,descuento_lineas_centavos,descuento_adicional_centavos,total_centavos,clave_operacion)"
               " VALUES (1,1,1,1,1,?,'2026-12-01',450,0,0,450,'v1')", (FECHA,))
    db.execute("INSERT INTO venta_detalle(id,venta_id,linea,presentacion_id,producto_id,precio_presentacion_id,descripcion,factor,cantidad,cantidad_base,precio_unitario_centavos,bruto_centavos,descuento_centavos,neto_centavos,categoria_control_id,es_antimicrobiano,elegible_puntos,canje_asignado_centavos)"
               " VALUES (11,1,1,1,1,1,'d',1,3,3,150,450,0,450,1,0,0,0)")
    db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora) VALUES (950,11,1,'VENTA',-3,'VENTA_DETALLE',11,'mv',1,?)", (FECHA,))
    db.execute("INSERT INTO venta_detalle_lote(id,venta_detalle_id,lote_id,ubicacion_id,cantidad_base,movimiento_stock_id) VALUES (1,11,11,1,3,950)")
    return db.execute("SELECT lote_id, cantidad_base, costo_centavos FROM v_costo_venta_tramo").fetchall()
db.execute("SAVEPOINT t")
try:
    check("costo de lo vendido: 3 tabletas x 190 = 570", costo_venta() == [(11, 3, 570)])
except sqlite3.DatabaseError as e:
    check(f"costo de lo vendido -> {e}", False)
db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
def bajo_costo():
    confirmar(compra_base())
    return db.execute("SELECT presentacion_id, precio_centavos, costo_presentacion_centavos FROM v_precio_bajo_costo ORDER BY presentacion_id").fetchall()
db.execute("SAVEPOINT t"); check("precio por debajo del costo: tableta 150 < 190, caja 3000 > 1900", bajo_costo() == [(1, 150, 190.0)]); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")
def vista_autorizacion():
    ctrl(auth_qty=100)
    return db.execute("SELECT autorizada_base, recibida_base, saldo_base FROM v_autorizacion_saldo").fetchone()
db.execute("SAVEPOINT t"); check("saldo de la autorización: 100 - 40 = 60", vista_autorizacion() == (100, 40, 60)); db.execute("ROLLBACK TO t"); db.execute("RELEASE t")

print("\nfallos:", fallos)
sys.exit(1 if fallos else 0)
