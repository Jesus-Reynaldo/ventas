import sqlite3, sys

db = sqlite3.connect(":memory:", isolation_level=None)
db.execute("PRAGMA foreign_keys = ON")
db.execute("PRAGMA recursive_triggers = ON")
for ruta in sys.argv[1:]:
    db.executescript(open(ruta, encoding="utf-8").read())

db.executescript("""
INSERT INTO usuario(id,nombre,rol) VALUES (1,'cajero','CAJERO'),(2,'supervisor','SUPERVISOR'),(4,'supervisor2','SUPERVISOR'),(5,'cajero2','CAJERO');
INSERT INTO tope_descuento_rol VALUES ('SUPERVISOR', 2000, 1);
INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,categoria_control_id,es_antimicrobiano,unidad_base) VALUES
 (1,'P1','MEDICAMENTO','Libre',1,0,'tableta'),
 (2,'P2','MEDICAMENTO','Receta',2,0,'tableta'),
 (3,'P3','MEDICAMENTO','Antibiotico',1,1,'tableta');
INSERT INTO presentacion(id,producto_id,nombre,factor) VALUES (1,1,'Unidad',1),(2,2,'Unidad',1),(3,3,'Unidad',1),(4,1,'Caja x10',10);
INSERT INTO precio_presentacion(id,presentacion_id,precio_centavos,vigente_desde,usuario_id) VALUES
 (1,1,2500,'2026-01-01 00:00:00',1),(2,2,6000,'2026-01-01 00:00:00',1),(3,3,1000,'2026-01-01 00:00:00',1),(4,4,20000,'2026-01-01 00:00:00',1);
INSERT INTO ubicacion(id,nombre,permite_venta) VALUES (1,'Mostrador',1),(2,'Devoluciones',0);
INSERT INTO lote(id,producto_id,numero,fecha_vencimiento) VALUES (1,1,'A','2027-06-30'),(2,2,'B','2027-06-30'),(3,3,'C','2027-06-30');
INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES
 (1,1,'COMPRA',100,'s1',1,'2026-11-01 10:00:00'),(2,1,'COMPRA',100,'s2',1,'2026-11-01 10:00:00'),(3,1,'COMPRA',100,'s3',1,'2026-11-01 10:00:00');
INSERT INTO cliente(id,tipo_documento,numero_documento,nombre) VALUES (1,'CI','1','Uno');
INSERT INTO cuenta_puntos(id,cliente_id) VALUES (1,1);
INSERT INTO movimiento_puntos(id,cuenta_id,tipo,puntos,vence_el,programa_id,clave_operacion,usuario_id,fecha_hora)
 VALUES (1,1,'ACUMULACION',1000,'2027-12-01',1,'kp1',1,'2026-11-01 10:00:00');
INSERT INTO promocion(id,nombre,tipo,porcentaje_pb,vigente_desde) VALUES (1,'10%','PORCENTAJE',1000,'2026-01-01');
INSERT INTO punto_venta(id,nombre) VALUES (1,'Caja 1');
INSERT INTO turno_caja(id,punto_venta_id,usuario_id,apertura_centavos) VALUES (1,1,1,10000);
""")

FECHA = "2026-12-01 15:00:00"
fallos = 0
def check(nombre, ok):
    global fallos
    fallos += not ok
    print(("OK   " if ok else "FALLA"), nombre)

def L(prod=1, pres=1, pid=1, cant=1, precio=2500, desc=0, elig=1, canje=0, cat=1, antim=0, lote=1,
      ubic=1, factor=1, kind="promo", aut=None, user=None):
    return dict(prod=prod, pres=pres, pid=pid, cant=cant, precio=precio, desc=desc, elig=elig, canje=canje,
                cat=cat, antim=antim, lote=lote, ubic=ubic, factor=factor, kind=kind, aut=aut, user=user)

def nueva_venta(vid, numero, lineas, *, cliente=1, programa=1, user=1, turno=1, pagos=None, total_extra=0, sin_tramo=False, sin_acum=False):
    bruto = sum(l["cant"] * l["precio"] for l in lineas)
    dl = sum(l["desc"] for l in lineas)
    canje = sum(l["canje"] for l in lineas)
    total = bruto - dl - canje
    db.execute("INSERT INTO venta(id,punto_venta_id,numero,turno_id,usuario_id,cliente_id,programa_id,fecha_hora,fecha_local,"
               "bruto_centavos,descuento_lineas_centavos,descuento_adicional_centavos,total_centavos,clave_operacion)"
               " VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
               (vid, 1, numero, turno, user, cliente, programa, FECHA, "2026-12-01", bruto, dl, canje, total + total_extra, f"v{vid}"))
    for i, l in enumerate(lineas, 1):
        did, mid = vid * 10 + i, vid * 100 + i
        base = l["cant"] * l["factor"]
        db.execute("INSERT INTO venta_detalle(id,venta_id,linea,presentacion_id,producto_id,precio_presentacion_id,descripcion,factor,"
                   "cantidad,cantidad_base,precio_unitario_centavos,bruto_centavos,descuento_centavos,neto_centavos,"
                   "categoria_control_id,es_antimicrobiano,elegible_puntos,canje_asignado_centavos)"
                   " VALUES (?,?,?,?,?,?,'d',?,?,?,?,?,?,?,?,?,?,?)",
                   (did, vid, i, l["pres"], l["prod"], l["pid"], l["factor"], l["cant"], base, l["precio"],
                    l["cant"] * l["precio"], l["desc"], l["cant"] * l["precio"] - l["desc"], l["cat"], l["antim"],
                    l["elig"], l["canje"]))
        if sin_tramo:
            continue
        db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora)"
                   " VALUES (?,?,?,'VENTA',?,'VENTA_DETALLE',?,?,1,?)", (900 + mid, l["lote"], l["ubic"], -base, did, f"m{mid}", FECHA))
        db.execute("INSERT INTO venta_detalle_lote(id,venta_detalle_id,lote_id,ubicacion_id,cantidad_base,movimiento_stock_id)"
                   " VALUES (?,?,?,?,?,?)", (mid, did, l["lote"], l["ubic"], base, 900 + mid))
    if pagos is None:
        pagos = [(1, total, 10000 if total <= 10000 else total, None)]
    for medio, monto, entregado, ref in pagos:
        db.execute("INSERT INTO pago(venta_id,medio_pago_id,monto_centavos,entregado_centavos,referencia) VALUES (?,?,?,?,?)",
                   (vid, medio, monto, entregado, ref))
    if canje:
        pts = canje // 10
        db.execute("INSERT INTO movimiento_puntos(id,cuenta_id,tipo,puntos,programa_id,venta_id,clave_operacion,usuario_id,fecha_hora)"
                   " VALUES (?,1,'CANJE',?,1,?,?,1,?)", (vid * 100 + 90, -pts, vid, f"kc{vid}", FECHA))
        db.execute("INSERT INTO asignacion_puntos VALUES (1,?,?)", (vid * 100 + 90, pts))
    for i, l in enumerate(lineas, 1):
        if l["desc"] > 0:
            if l["kind"] == "promo":
                db.execute("INSERT INTO descuento_aplicado(venta_id,venta_detalle_id,origen,promocion_id,descripcion,monto_centavos,usuario_id)"
                           " VALUES (?,?,'PROMOCION',1,'p',?,1)", (vid, vid * 10 + i, l["desc"]))
            else:
                db.execute("INSERT INTO descuento_aplicado(venta_id,venta_detalle_id,origen,descripcion,monto_centavos,motivo,usuario_id,autorizado_por)"
                           " VALUES (?,?,'MANUAL','m',?,'cliente frecuente',?,?)", (vid, vid * 10 + i, l["desc"], l["user"] or user, l["aut"]))
    if canje:
        db.execute("INSERT INTO descuento_aplicado(venta_id,origen,movimiento_puntos_id,descripcion,monto_centavos,usuario_id)"
                   " VALUES (?,'PUNTOS',?,'puntos',?,1)", (vid, vid * 100 + 90, canje))
    if programa:
        base_el = sum(l["cant"] * l["precio"] - l["desc"] - l["canje"] for l in lineas if l["elig"])
        puntos = base_el // 1000
        if puntos:
            db.execute("INSERT INTO movimiento_puntos(id,cuenta_id,tipo,puntos,vence_el,programa_id,venta_id,clave_operacion,usuario_id,fecha_hora)"
                       " VALUES (?,1,'ACUMULACION',?,'2027-12-01',1,?,?,1,?)", (vid * 100 + 95, puntos, vid, f"ka{vid}", FECHA))
        if not sin_acum:
            db.execute("INSERT INTO acumulacion_venta VALUES (?,1,1,?,?)", (vid, base_el, puntos))
    return vid

def problemas(vid):
    return sorted({r[0] for r in db.execute("SELECT problema FROM v_venta_descuadre WHERE venta_id=?", (vid,))})

def escenario(nombre, fn, esperado_error=None, esperado_problemas=None):
    db.execute("SAVEPOINT t")
    try:
        try:
            r = fn()
            if esperado_error:
                check(f"{nombre} (debía rechazarse)", False)
            elif esperado_problemas is not None:
                check(f"{nombre} -> {problemas(r)}", problemas(r) == sorted(esperado_problemas))
            else:
                check(nombre, True)
        except sqlite3.DatabaseError as e:
            ok = bool(esperado_error) and esperado_error.lower() in str(e).lower()
            check(f"{nombre} -> {e}", ok)
    finally:
        db.execute("ROLLBACK TO t"); db.execute("RELEASE t")

print("--- venta del ejemplo (A elegible con promoción y canje, B bajo receta)")
nueva_venta(1, 1, [L(cant=2, precio=2500, desc=500, canje=2000), L(prod=2, pres=2, pid=2, precio=6000, elig=0, cat=2, lote=2)])
check("venta confirmada sin descuadres", problemas(1) == [])
check("total 85,00", db.execute("SELECT total_centavos FROM venta WHERE id=1").fetchone()[0] == 8500)
check("puntos ganados: 2", db.execute("SELECT puntos FROM acumulacion_venta WHERE venta_id=1").fetchone()[0] == 2)
check("stock descontado", db.execute("SELECT cantidad FROM existencia WHERE lote_id=1").fetchone()[0] == 98)
check("efectivo esperado 185,00", db.execute("SELECT esperado_centavos FROM v_turno_efectivo WHERE turno_id=1").fetchone()[0] == 18500)

print("--- elegibilidad y canje")
escenario("producto de receta marcado elegible", lambda: nueva_venta(2, 2, [L(prod=2, pres=2, pid=2, precio=6000, elig=1, cat=2, lote=2)]), "elegibilidad")
escenario("antimicrobiano marcado elegible", lambda: nueva_venta(2, 2, [L(prod=3, pres=3, pid=3, precio=1000, elig=1, antim=1, lote=3)]), "elegibilidad")
escenario("antimicrobiano no elegible", lambda: nueva_venta(2, 2, [L(prod=3, pres=3, pid=3, precio=1000, elig=0, antim=1, lote=3)]), esperado_problemas=[])
escenario("canje sobre producto no elegible", lambda: nueva_venta(2, 2, [L(prod=2, pres=2, pid=2, precio=6000, elig=0, cat=2, lote=2, canje=1000)]), "no elegibles")
escenario("canje sobre el tope del 50 %", lambda: nueva_venta(2, 2, [L(cant=2, precio=2500, canje=2600)]), esperado_problemas=["CANJE_SOBRE_EL_TOPE"])
escenario("canje dentro del tope (50 % exacto)", lambda: nueva_venta(2, 2, [L(cant=2, precio=2500, canje=2500)]), esperado_problemas=[])
escenario("tope no cuenta el producto no elegible", lambda: nueva_venta(2, 2, [L(precio=2500, canje=1300), L(prod=2, pres=2, pid=2, precio=6000, elig=0, cat=2, lote=2)]), esperado_problemas=["CANJE_SOBRE_EL_TOPE"])
escenario("canje sin puntos suficientes", lambda: nueva_venta(2, 2, [L(cant=20, precio=2500, canje=25000)]), "insuficientes")

print("--- descuento manual")
escenario("cajero sin tope configurado", lambda: nueva_venta(2, 2, [L(cant=2, desc=100, kind="manual")]), "autorización")
escenario("cajero con autorización de supervisor", lambda: nueva_venta(2, 2, [L(cant=2, desc=500, kind="manual", aut=2)]), esperado_problemas=[])
escenario("autoriza el propio usuario", lambda: nueva_venta(2, 2, [L(cant=2, desc=100, kind="manual", aut=1)]), "autorización")
escenario("autoriza un cajero sin permiso", lambda: nueva_venta(2, 2, [L(cant=2, desc=100, kind="manual", aut=5)]), "autorización")
escenario("descuento mayor que el tope del autorizador", lambda: nueva_venta(2, 2, [L(cant=2, desc=1500, kind="manual", aut=2)]), "autorización")
escenario("manual sin motivo en una línea (CHECK de 002)", lambda: db.execute("INSERT INTO descuento_aplicado(venta_id,venta_detalle_id,origen,descripcion,monto_centavos,usuario_id,autorizado_por) VALUES (1,12,'MANUAL','m',1,1,2)"), "check")
escenario("manual sin línea", lambda: db.execute("INSERT INTO descuento_aplicado(venta_id,origen,descripcion,monto_centavos,motivo,usuario_id,autorizado_por) VALUES (1,'MANUAL','m',1,'x',1,2)"), "por línea")
escenario("promoción y manual en la misma línea", lambda: (nueva_venta(2, 2, [L(cant=2, desc=500)]), db.execute("INSERT INTO descuento_aplicado(venta_id,venta_detalle_id,origen,descripcion,monto_centavos,motivo,usuario_id,autorizado_por) VALUES (2,21,'MANUAL','m',1,'x',1,2)")), "no se acumulan")

print("--- coherencia de la línea y del stock")
escenario("precio distinto al vigente", lambda: nueva_venta(2, 2, [L(precio=2400)]), "catálogo")
escenario("factor distinto", lambda: nueva_venta(2, 2, [L(factor=2)]), "catálogo")
escenario("caja x10 descuenta 10 unidades", lambda: nueva_venta(2, 2, [L(pres=4, pid=4, cant=1, precio=20000, factor=10)]), esperado_problemas=[])
escenario("lote de otro producto", lambda: nueva_venta(2, 2, [L(lote=2)]), "producto")
escenario("lote vencido", lambda: (db.execute("UPDATE lote SET fecha_vencimiento='2026-01-01' WHERE id=1 AND 0"), db.execute("INSERT INTO lote(id,producto_id,numero,fecha_vencimiento) VALUES (9,1,'V','2026-06-01')"), db.execute("INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (9,1,'SALDO_INICIAL',5,'sv',1,'2026-01-01 10:00:00')"), nueva_venta(2, 2, [L(lote=9)])), "no habilitados")
escenario("stock insuficiente", lambda: nueva_venta(2, 2, [L(cant=101, precio=2500)]), "cantidad >= 0")
escenario("línea sin tramos de lote", lambda: nueva_venta(2, 2, [L(cant=2)], sin_tramo=True), esperado_problemas=["LOTES_NO_COINCIDEN_CON_LA_LINEA"])
escenario("tramo mayor que la línea", lambda: db.execute("INSERT INTO venta_detalle_lote(venta_detalle_id,lote_id,ubicacion_id,cantidad_base,movimiento_stock_id) VALUES (11,1,1,1,901)"), "exceden")

print("--- totales y pagos")
escenario("total distinto a lo calculado", lambda: nueva_venta(2, 2, [L()], total_extra=1), "check")
escenario("pago que no cubre", lambda: nueva_venta(2, 2, [L()], pagos=[(1, 1000, 1000, None)]), esperado_problemas=["PAGOS_NO_CUBREN_EL_TOTAL"])
escenario("pago mixto", lambda: nueva_venta(2, 2, [L()], pagos=[(1, 1000, 1000, None), (3, 1500, 1500, "QR-1")]), esperado_problemas=[])
escenario("tarjeta sin referencia", lambda: nueva_venta(2, 2, [L()], pagos=[(2, 2500, 2500, None)]), "referencia")
escenario("QR con vuelto", lambda: nueva_venta(2, 2, [L()], pagos=[(3, 2500, 3000, "x")]), "entregado")
escenario("número repetido", lambda: nueva_venta(2, 1, [L()]), "unique")
escenario("venta de otro usuario en el turno", lambda: nueva_venta(2, 2, [L()], user=5), "turno")
escenario("venta sin cliente ni programa", lambda: nueva_venta(2, 2, [L(elig=0)], cliente=None, programa=None), esperado_problemas=[])
escenario("programa sin cliente", lambda: nueva_venta(2, 2, [L()], cliente=None), "check")
escenario("acumulación faltante", lambda: nueva_venta(2, 2, [L()], sin_acum=True), esperado_problemas=["ACUMULACION_NO_COINCIDE"])
escenario("editar una venta", lambda: db.execute("UPDATE venta SET total_centavos=1 WHERE id=1"), "anulada")
escenario("borrar una línea", lambda: db.execute("DELETE FROM venta_detalle WHERE id=11"), "no se eliminan")

print("--- caja")
db.execute("INSERT INTO movimiento_caja(turno_id,tipo,monto_centavos,motivo,usuario_id) VALUES (1,'RETIRO',3000,'envío a bóveda',1)")
check("retiro reduce el efectivo esperado", db.execute("SELECT esperado_centavos FROM v_turno_efectivo WHERE turno_id=1").fetchone()[0] == 15500)
def cerrar(esperado, contado, obs=None):
    db.execute("UPDATE turno_caja SET estado='CERRADO', cerrado_en=datetime('now'), cerrado_por=1, esperado_efectivo_centavos=?, contado_efectivo_centavos=?, diferencia_centavos=?, observacion=? WHERE id=1",
               (esperado, contado, contado - esperado, obs))
escenario("cierre con esperado incorrecto", lambda: cerrar(18500, 18500), "no coincide")
escenario("cierre con diferencia sin observación", lambda: cerrar(15500, 15000), "check")
escenario("cierre con diferencia y observación", lambda: cerrar(15500, 15000, "faltante Bs 5"))
escenario("venta en turno cerrado", lambda: (cerrar(15500, 15500), nueva_venta(2, 2, [L()])), "turno")
escenario("movimiento en turno cerrado", lambda: (cerrar(15500, 15500), db.execute("INSERT INTO movimiento_caja(turno_id,tipo,monto_centavos,motivo,usuario_id) VALUES (1,'INGRESO',1,'x',1)")), "no está abierto")
escenario("reabrir turno", lambda: (cerrar(15500, 15500), db.execute("UPDATE turno_caja SET estado='ABIERTO', cerrado_en=NULL, cerrado_por=NULL, esperado_efectivo_centavos=NULL, contado_efectivo_centavos=NULL, diferencia_centavos=NULL WHERE id=1")), "cerrado")
escenario("segundo turno abierto en la misma caja", lambda: db.execute("INSERT INTO turno_caja(punto_venta_id,usuario_id,apertura_centavos) VALUES (1,5,0)"), "unique")
escenario("movimiento de caja sin motivo", lambda: db.execute("INSERT INTO movimiento_caja(turno_id,tipo,monto_centavos,motivo,usuario_id) VALUES (1,'GASTO',1,' ',1)"), "check")

print("--- devoluciones")
def devolver(did, venta, tipo, detalles, reembolso, neto, medio=1, user=1, restituidos=0, revertidos=0):
    db.execute("INSERT INTO devolucion(id,venta_id,tipo,turno_id,usuario_id,motivo,neto_devuelto_centavos,puntos_restituidos,puntos_revertidos,reembolso_centavos,medio_pago_id,clave_operacion)"
               " VALUES (?,?,?,1,?,'cliente',?,?,?,?,?,?)", (did, venta, tipo, user, neto, restituidos, revertidos, reembolso, medio, f"d{did}"))
    for n, (det, cant, base, vdl, lote, ubic, mov_ubic) in enumerate(detalles, 1):
        ddid = did * 10 + n
        db.execute("INSERT INTO devolucion_detalle(id,devolucion_id,venta_detalle_id,cantidad,cantidad_base) VALUES (?,?,?,?,?)", (ddid, did, det, cant, base))
        db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora)"
                   " VALUES (?,?,?,'DEVOLUCION_CLIENTE',?,'DEVOLUCION_DETALLE',?,?,1,?)", (800 + ddid, lote, mov_ubic, base, ddid, f"md{ddid}", FECHA))
        db.execute("INSERT INTO devolucion_detalle_lote(devolucion_detalle_id,venta_detalle_lote_id,ubicacion_id,cantidad_base,movimiento_stock_id) VALUES (?,?,?,?,?)",
                   (ddid, vdl, ubic, base, 800 + ddid))
    return venta

escenario("devolución de B", lambda: devolver(1, 1, "DEVOLUCION", [(12, 1, 1, 102, 2, 2, 2)], 6000, 6000), esperado_problemas=[])
escenario("la devolución reduce el efectivo", lambda: (devolver(1, 1, "DEVOLUCION", [(12, 1, 1, 102, 2, 2, 2)], 6000, 6000),
          check("efectivo esperado 95,00 (185 - 30 retiro - 60 devolución)", db.execute("SELECT esperado_centavos FROM v_turno_efectivo WHERE turno_id=1").fetchone()[0] == 9500), 1)[2], esperado_problemas=[])
escenario("devolver a ubicación con venta", lambda: devolver(1, 1, "DEVOLUCION", [(12, 1, 1, 102, 2, 1, 1)], 6000, 6000), "sin venta")
escenario("devolver más de lo vendido", lambda: devolver(1, 1, "DEVOLUCION", [(12, 2, 2, 102, 2, 2, 2)], 6000, 6000), "mayor")
escenario("devolver dos veces", lambda: (devolver(1, 1, "DEVOLUCION", [(12, 1, 1, 102, 2, 2, 2)], 6000, 6000), devolver(2, 1, "DEVOLUCION", [(12, 1, 1, 102, 2, 2, 2)], 0, 0)), "mayor")
escenario("tramo de otra línea", lambda: devolver(1, 1, "DEVOLUCION", [(12, 1, 1, 101, 1, 2, 2)], 6000, 6000), "devolución de lote")
escenario("reembolso sin medio de pago", lambda: devolver(1, 1, "DEVOLUCION", [(12, 1, 1, 102, 2, 2, 2)], 6000, 6000, medio=None), "check")
escenario("devolución con el turno de otro usuario", lambda: devolver(1, 1, "DEVOLUCION", [(12, 1, 1, 102, 2, 2, 2)], 6000, 6000, user=5), "turno")
escenario("anulación parcial", lambda: devolver(1, 1, "ANULACION", [(12, 1, 1, 102, 2, 2, 2)], 6000, 6000), esperado_problemas=["ANULACION_NO_CUBRE_LA_VENTA"])
escenario("devolución con detalle sin lotes", lambda: (db.execute("INSERT INTO devolucion(id,venta_id,tipo,turno_id,usuario_id,motivo,neto_devuelto_centavos,reembolso_centavos,medio_pago_id,clave_operacion) VALUES (1,1,'DEVOLUCION',1,1,'x',0,0,1,'dx')"),
          db.execute("INSERT INTO devolucion_detalle(devolucion_id,venta_detalle_id,cantidad,cantidad_base) VALUES (1,12,1,1)"), 1)[2], esperado_problemas=["DEVOLUCION_SIN_LOTES_COMPLETOS"])

def anular():
    devolver(1, 1, "ANULACION", [(11, 2, 2, 101, 1, 2, 2), (12, 1, 1, 102, 2, 2, 2)], 8500, 10500, restituidos=200, revertidos=2)
    db.execute("INSERT INTO movimiento_puntos(cuenta_id,tipo,puntos,vence_el,programa_id,venta_id,devolucion_id,clave_operacion,usuario_id,fecha_hora) VALUES (1,'RESTITUCION_CANJE',200,'2027-12-01',1,1,1,'kr1',1,?)", (FECHA,))
    db.execute("UPDATE venta SET estado='ANULADA' WHERE id=1")
    return 1
escenario("anulación completa", anular, esperado_problemas=[])
escenario("anular sin registrar la anulación", lambda: db.execute("UPDATE venta SET estado='ANULADA' WHERE id=1"), "anulación")
escenario("una venta anulada no se devuelve", lambda: (anular(), devolver(2, 1, "DEVOLUCION", [(12, 1, 1, 102, 2, 2, 2)], 0, 0)), "devolvible")
escenario("reactivar una venta anulada", lambda: (anular(), db.execute("UPDATE venta SET estado='COMPLETADA' WHERE id=1")), "anulada")

print("fallos:", fallos)
