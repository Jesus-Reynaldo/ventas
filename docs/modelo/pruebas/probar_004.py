import sqlite3, sys

db = sqlite3.connect(":memory:", isolation_level=None)
db.execute("PRAGMA foreign_keys = ON")
db.execute("PRAGMA recursive_triggers = ON")
for ruta in sys.argv[1:]:
    db.executescript(open(ruta, encoding="utf-8").read())

FECHA = "2026-12-01 15:00:00"
db.executescript("""
INSERT INTO usuario(id,nombre,rol) VALUES (1,'cajero','CAJERO'),(2,'supervisor','SUPERVISOR');
INSERT INTO principio_activo(id,nombre) VALUES (1,'paracetamol'),(2,'amoxicilina'),(3,'diazepam'),(4,'morfina'),(5,'enalapril'),(6,'insulina');
INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,categoria_control_id,es_antimicrobiano,cadena_frio,unidad_base) VALUES
 (1,'P1','MEDICAMENTO','Libre',1,0,0,'tableta'),
 (2,'P2','MEDICAMENTO','Receta',2,0,0,'tableta'),
 (3,'P3','MEDICAMENTO','Antibiotico',1,1,0,'capsula'),
 (4,'P4','MEDICAMENTO','Psicotropico',3,0,0,'tableta'),
 (5,'P5','MEDICAMENTO','Estupefaciente',4,0,0,'ampolla'),
 (6,'P6','MEDICAMENTO','Insulina',2,0,1,'frasco');
INSERT INTO producto_principio_activo VALUES (1,1,'500 mg'),(2,5,'10 mg'),(3,2,'500 mg'),(4,3,'5 mg'),(5,4,'10 mg'),(6,6,'100 UI');
INSERT INTO presentacion(id,producto_id,nombre,factor) VALUES (1,1,'U',1),(2,2,'U',1),(3,3,'U',1),(4,4,'U',1),(5,5,'U',1),(6,6,'U',1);
INSERT INTO precio_presentacion(id,presentacion_id,precio_centavos,vigente_desde,usuario_id) VALUES
 (1,1,1000,'2026-01-01 00:00:00',1),(2,2,2000,'2026-01-01 00:00:00',1),(3,3,1500,'2026-01-01 00:00:00',1),
 (4,4,3000,'2026-01-01 00:00:00',1),(5,5,5000,'2026-01-01 00:00:00',1),(6,6,9000,'2026-01-01 00:00:00',1);
INSERT INTO ubicacion(id,nombre,permite_venta,tipo) VALUES (1,'Mostrador',1,'GENERAL'),(2,'Cuarentena',0,'CUARENTENA'),(3,'Destruccion',0,'DESTRUCCION'),(4,'Bodega sin venta',0,'GENERAL');
INSERT INTO lote(id,producto_id,numero,fecha_vencimiento) VALUES (1,1,'L1','2027-06-30'),(2,2,'L2','2027-06-30'),(3,3,'L3','2027-06-30'),(4,4,'L4','2027-06-30'),(5,5,'L5','2027-06-30'),(6,6,'L6','2027-06-30');
INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES
 (1,1,'COMPRA',100,'s1',1,'2026-11-01 10:00:00'),(2,1,'COMPRA',100,'s2',1,'2026-11-01 10:00:00'),
 (3,1,'COMPRA',100,'s3',1,'2026-11-01 10:00:00'),(6,1,'COMPRA',100,'s6',1,'2026-11-01 10:00:00');
INSERT INTO punto_venta(id,nombre) VALUES (1,'Caja 1');
INSERT INTO turno_caja(id,punto_venta_id,usuario_id,apertura_centavos) VALUES (1,1,1,10000);
""")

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
            check(f"{nombre} -> {str(e)[:110]}", bool(error) and error.lower() in str(e).lower())
    finally:
        db.execute("ROLLBACK TO t"); db.execute("RELEASE t")

def asiento(tipo, prod, lote, cant, mov, libro, *, venta_detalle=None, receta=None, doc=None, motivo=None, numero=None, saldo=None, fecha=FECHA):
    n = db.execute("SELECT coalesce(max(numero),0) FROM asiento_libro WHERE libro=?", (libro,)).fetchone()[0]
    s = db.execute("SELECT coalesce((SELECT saldo_base FROM asiento_libro WHERE libro=? AND producto_id=? ORDER BY id DESC LIMIT 1),0)", (libro, prod)).fetchone()[0]
    db.execute("INSERT INTO asiento_libro(libro,numero,fecha_hora,tipo,producto_id,lote_id,cantidad_base,saldo_base,movimiento_stock_id,venta_detalle_id,receta_id,documento_referencia,motivo,usuario_id)"
               " VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,1)",
               (libro, numero or n + 1, fecha, tipo, prod, lote, cant, saldo if saldo is not None else s + cant, mov, venta_detalle, receta, doc, motivo))

def compra_ctrl(mid, lote, prod, libro, cant, doc="AUT-1", con_asiento=True):
    f = "2026-11-01 10:00:00"
    db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (?,?,1,'COMPRA',?,?,1,?)",
               (mid, lote, cant, f"c{mid}", f))
    if con_asiento:
        asiento("INGRESO", prod, lote, cant, mid, libro, doc=doc, fecha=f)

def receta(rid, tipo, items, emision="2026-11-28", registrada="2026-12-01 14:00:00", formulario=None, retenida=None, archivo=None,
           medico="Dr. Perez", matricula="M-123", paciente="Ana Rojas", doc="1234567"):
    if retenida is None:
        retenida = 0 if tipo == "SIMPLE" else 1
    if archivo is None and retenida:
        archivo = f"ARCH-{rid}"
    if formulario is None and tipo == "VALORADA":
        formulario = f"VAL-{rid}"
    db.execute("INSERT INTO receta(id,tipo,numero_formulario,fecha_emision,medico_nombre,medico_matricula,paciente_nombre,paciente_documento,retenida,codigo_archivo,registrada_por,registrada_en)"
               " VALUES (?,?,?,?,?,?,?,?,?,?,1,?)", (rid, tipo, formulario, emision, medico, matricula, paciente, doc, retenida, archivo, registrada))
    for i, (pa, cant) in enumerate(items, 1):
        db.execute("INSERT INTO receta_item(id,receta_id,principio_activo_id,cantidad_base) VALUES (?,?,?,?)", (rid * 10 + i, rid, pa, cant))
    return rid

def venta_rx(vid, numero, prod, lote, cant, precio, cat, antim=0, *, libro=None, rec=None, item=None, qty=None, retiro=True, con_asiento=True):
    did, mid = vid * 10 + 1, vid * 100 + 1
    total = cant * precio
    db.execute("INSERT INTO venta(id,punto_venta_id,numero,turno_id,usuario_id,fecha_hora,fecha_local,bruto_centavos,descuento_lineas_centavos,descuento_adicional_centavos,total_centavos,clave_operacion)"
               " VALUES (?,1,?,1,1,?,'2026-12-01',?,0,0,?,?)", (vid, numero, FECHA, total, total, f"v{vid}"))
    db.execute("INSERT INTO venta_detalle(id,venta_id,linea,presentacion_id,producto_id,precio_presentacion_id,descripcion,factor,cantidad,cantidad_base,precio_unitario_centavos,bruto_centavos,descuento_centavos,neto_centavos,categoria_control_id,es_antimicrobiano,elegible_puntos)"
               " VALUES (?,?,1,?,?,?,'d',1,?,?,?,?,0,?,?,?,0)", (did, vid, prod, prod, prod, cant, cant, precio, total, total, cat, antim))
    db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora)"
               " VALUES (?,?,1,'VENTA',?,'VENTA_DETALLE',?,?,1,?)", (900 + mid, lote, -cant, did, f"m{mid}", FECHA))
    db.execute("INSERT INTO venta_detalle_lote(id,venta_detalle_id,lote_id,ubicacion_id,cantidad_base,movimiento_stock_id) VALUES (?,?,?,1,?,?)",
               (mid, did, lote, cant, 900 + mid))
    db.execute("INSERT INTO pago(venta_id,medio_pago_id,monto_centavos,entregado_centavos) VALUES (?,1,?,?)", (vid, total, total))
    if item:
        db.execute("INSERT INTO dispensacion(receta_item_id,venta_detalle_id,cantidad_base) VALUES (?,?,?)", (item, did, qty or cant))
    if retiro:
        db.execute("INSERT INTO venta_retiro VALUES (?,?,?,?,?)", (vid, "Luis Rojas", "CI", "7654321", "FAMILIAR"))
    if libro and con_asiento:
        asiento("EGRESO_VENTA", prod, lote, -cant, 900 + mid, libro, venta_detalle=did, receta=rec)
    return vid

# Existencias iniciales de controlados, con asiento
compra_ctrl(701, 4, 4, "PSICOTROPICOS", 100)
compra_ctrl(702, 5, 5, "ESTUPEFACIENTES", 100, doc="AUT-EST-1")

print("--- configuración y datos de la receta")
check("libros por categoría", db.execute("SELECT group_concat(codigo||':'||coalesce(libro,'-'),' ') FROM categoria_control ORDER BY id").fetchone()[0] ==
      "LIBRE:- RECETA:- PSICOTROPICO:PSICOTROPICOS ESTUPEFACIENTE:ESTUPEFACIENTES")
check("vigencias confirmadas: simple 15, archivada 10, valorada 5",
      db.execute("SELECT group_concat(tipo||':'||vigencia_dias||':'||exige_retencion, ' ') FROM (SELECT * FROM politica_receta ORDER BY vigencia_dias DESC)").fetchone()[0]
      == "SIMPLE:15:0 ARCHIVADA:10:1 VALORADA:5:1")
escenario("cambiar la política sin indicar usuario", lambda: db.execute("UPDATE politica_receta SET vigencia_dias=20 WHERE tipo='SIMPLE'"), "indique el usuario")
escenario("cambiar la política con usuario deja historial", lambda: (db.execute("UPDATE politica_receta SET vigencia_dias=20, modificado_por=2, modificado_en='2026-12-01 10:00:00' WHERE tipo='SIMPLE'"),
          check("  historial 15 -> 20 por el usuario 2", db.execute("SELECT vigencia_anterior, vigencia_nueva, modificado_por FROM politica_receta_historial").fetchone() == (15, 20, 2)))[0])
escenario("borrar una política", lambda: db.execute("DELETE FROM politica_receta WHERE tipo='SIMPLE'"), "no se elimina")
escenario("editar el historial", lambda: (db.execute("UPDATE politica_receta SET vigencia_dias=20, modificado_por=2, modificado_en='x' WHERE tipo='SIMPLE'"), db.execute("UPDATE politica_receta_historial SET vigencia_nueva=1")), "no se edita")
escenario("cuarentena que permite venta", lambda: db.execute("INSERT INTO ubicacion(id,nombre,permite_venta,tipo) VALUES (9,'x',1,'CUARENTENA')"), "check")
escenario("receta completa", lambda: receta(1, "ARCHIVADA", [(3, 30)]))
escenario("valorada sin retención", lambda: receta(1, "VALORADA", [(4, 5)], retenida=0), "política")
escenario("valorada sin número de formulario", lambda: db.execute("INSERT INTO receta(id,tipo,fecha_emision,medico_nombre,medico_matricula,paciente_nombre,paciente_documento,retenida,codigo_archivo,registrada_por,registrada_en) VALUES (1,'VALORADA','2026-11-28','D','M','P','1',1,'A1',1,'2026-12-01 14:00:00')"), "política")
escenario("retenida sin código de archivo", lambda: db.execute("INSERT INTO receta(id,tipo,fecha_emision,medico_nombre,medico_matricula,paciente_nombre,paciente_documento,retenida,registrada_por,registrada_en) VALUES (1,'ARCHIVADA','2026-11-28','D','M','P','1',1,1,'2026-12-01 14:00:00')"), "check")
escenario("médico sin matrícula", lambda: receta(1, "SIMPLE", [(2, 10)], matricula=" "), "check")
escenario("paciente sin documento", lambda: receta(1, "SIMPLE", [(2, 10)], doc=""), "check")
escenario("emisión posterior al registro", lambda: receta(1, "SIMPLE", [(2, 10)], emision="2026-12-05"), "check")
escenario("formulario repetido", lambda: (receta(1, "VALORADA", [(4, 5)], formulario="V-1"), receta(2, "VALORADA", [(4, 5)], formulario="V-1")), "unique")
escenario("código de archivo repetido", lambda: (receta(1, "ARCHIVADA", [(3, 5)], archivo="A-1"), receta(2, "ARCHIVADA", [(3, 5)], archivo="A-1")), "unique")
escenario("editar una receta", lambda: (receta(1, "SIMPLE", [(2, 10)]), db.execute("UPDATE receta SET medico_nombre='Otro' WHERE id=1")), "anulada")
escenario("anular sin motivo", lambda: (receta(1, "SIMPLE", [(2, 10)]), db.execute("UPDATE receta SET estado='ANULADA' WHERE id=1")), "check")
escenario("anular con motivo", lambda: (receta(1, "SIMPLE", [(2, 10)]), db.execute("UPDATE receta SET estado='ANULADA', motivo_anulacion='error' WHERE id=1")))
escenario("borrar una receta", lambda: (receta(1, "SIMPLE", [(2, 10)]), db.execute("DELETE FROM receta WHERE id=1")), "no se eliminan")
escenario("editar lo prescrito", lambda: (receta(1, "SIMPLE", [(2, 10)]), db.execute("UPDATE receta_item SET cantidad_base=99")), "no se edita")

print("--- libros: asientos")
escenario("ingreso sin autorización/documento", lambda: (db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (710,4,1,'COMPRA',5,'c710',1,?)", (FECHA,)),
                                                          asiento("INGRESO", 4, 4, 5, 710, "PSICOTROPICOS", doc=" ")), "check")
escenario("asiento con número salteado", lambda: (db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (710,4,1,'COMPRA',5,'c710',1,?)", (FECHA,)),
                                                   asiento("INGRESO", 4, 4, 5, 710, "PSICOTROPICOS", doc="A", numero=9)), "sin saltos")
escenario("asiento con saldo incorrecto", lambda: (db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (710,4,1,'COMPRA',5,'c710',1,?)", (FECHA,)),
                                                    asiento("INGRESO", 4, 4, 5, 710, "PSICOTROPICOS", doc="A", saldo=999)), "saldo")
escenario("asiento en el libro equivocado", lambda: (db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (710,4,1,'COMPRA',5,'c710',1,?)", (FECHA,)),
                                                      asiento("INGRESO", 4, 4, 5, 710, "ESTUPEFACIENTES", doc="A")), "no coincide")
escenario("asiento de tipo distinto al movimiento", lambda: (db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,motivo,clave_operacion,usuario_id,fecha_hora) VALUES (710,4,1,'AJUSTE',5,'conteo','c710',1,?)", (FECHA,)),
                                                              asiento("INGRESO", 4, 4, 5, 710, "PSICOTROPICOS", doc="A")), "no coincide")
escenario("producto sin libro en un libro", lambda: (asiento("INGRESO", 1, 1, 5, 1, "PSICOTROPICOS", doc="A")), "no coincide")
escenario("compra sin asiento queda señalada", lambda: (compra_ctrl(711, 4, 4, "PSICOTROPICOS", 5, con_asiento=False), 0)[1] or
          check("  señales: " + str(sorted(r[2] for r in db.execute("SELECT * FROM v_libro_descuadre"))),
                sorted(r[2] for r in db.execute("SELECT * FROM v_libro_descuadre")) ==
                ["MOVIMIENTO_SIN_ASIENTO", "SALDO_DEL_LIBRO_NO_COINCIDE_CON_EL_STOCK"]) or 0)
check("libro y stock coinciden al inicio", db.execute("SELECT count(*) FROM v_libro_descuadre").fetchone()[0] == 0)
escenario("editar un asiento", lambda: db.execute("UPDATE asiento_libro SET motivo='x' WHERE id=1"), "no se editan")
escenario("borrar un asiento", lambda: db.execute("DELETE FROM asiento_libro"), "no se eliminan")
escenario("ajuste sin motivo", lambda: (db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,motivo,clave_operacion,usuario_id,fecha_hora) VALUES (712,4,1,'AJUSTE',-1,'conteo','c712',1,?)", (FECHA,)),
                                         asiento("AJUSTE", 4, 4, -1, 712, "PSICOTROPICOS")), "check")
escenario("ajuste con motivo", lambda: (db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,motivo,clave_operacion,usuario_id,fecha_hora) VALUES (712,4,1,'AJUSTE',-1,'conteo','c712',1,?)", (FECHA,)),
                                         asiento("AJUSTE", 4, 4, -1, 712, "PSICOTROPICOS", motivo="faltante en conteo")))

print("--- venta de psicotrópico (receta archivada)")
escenario("psicotrópico con todo en regla", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11))[1], problemas_esperados=[])
escenario("sin dispensación ni asiento", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, con_asiento=False))[1], problemas_esperados=["LINEA_SIN_RECETA", "LIBRO_FALTANTE"])
escenario("sin persona que retira", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11, retiro=False))[1], problemas_esperados=["RETIRANTE_FALTANTE"])
escenario("sin asiento en el libro", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11, con_asiento=False))[1], problemas_esperados=["LIBRO_FALTANTE"])
escenario("receta simple para un psicotrópico", lambda: (receta(1, "SIMPLE", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11))[1], problemas_esperados=["RECETA_DE_TIPO_INSUFICIENTE"])
escenario("receta anulada antes de vender", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), db.execute("UPDATE receta SET estado='ANULADA', motivo_anulacion='error' WHERE id=1"), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11))[2], problemas_esperados=["RECETA_ANULADA"])
escenario("receta emitida después de la venta", lambda: (receta(1, "ARCHIVADA", [(3, 30)], emision="2026-12-05", registrada="2026-12-06 10:00:00"), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11))[1], problemas_esperados=["RECETA_FUTURA"])
escenario("vigencia: último día válido (10 días)", lambda: (receta(1, "ARCHIVADA", [(3, 30)], emision="2026-11-21"), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11))[1], problemas_esperados=[])
escenario("vigencia: un día vencida (10 días)", lambda: (receta(1, "ARCHIVADA", [(3, 30)], emision="2026-11-20"), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11))[1], problemas_esperados=["RECETA_VENCIDA"])
escenario("vigencia sin configurar", lambda: (db.execute("UPDATE politica_receta SET vigencia_dias=NULL, modificado_por=2, modificado_en='x' WHERE tipo='ARCHIVADA'"), receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11))[2], problemas_esperados=["VIGENCIA_NO_CONFIGURADA"])
escenario("más de lo prescrito", lambda: (receta(1, "ARCHIVADA", [(3, 5)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11)), "supera lo prescrito")
escenario("principio activo distinto", lambda: (receta(1, "ARCHIVADA", [(4, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11)), "principio activo")
escenario("dispensar más que la línea", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11, qty=11)), "supera la cantidad")
escenario("asiento de egreso sin dispensación (BD lo impide)", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1)), "receta dispensada")
escenario("egreso con receta no dispensada en la línea", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), receta(2, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=2, item=11)), "receta dispensada")
escenario("dos ventas suman más que lo prescrito", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 20, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11), venta_rx(2, 2, 4, 4, 11, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11)), "supera lo prescrito")
escenario("dos ventas dentro de lo prescrito", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 20, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11), venta_rx(2, 2, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11))[2], problemas_esperados=[])
escenario("anular una receta ya dispensada", lambda: (receta(1, "ARCHIVADA", [(3, 30)]), venta_rx(1, 1, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=1, item=11), db.execute("UPDATE receta SET estado='ANULADA', motivo_anulacion='x' WHERE id=1")), "ya se dispensó")

print("--- venta de estupefaciente (receta valorada, 5 días)")
escenario("valorada de hace 3 días", lambda: (receta(1, "VALORADA", [(4, 5)], emision="2026-11-28"), venta_rx(1, 1, 5, 5, 2, 5000, 4, libro="ESTUPEFACIENTES", rec=1, item=11))[1], problemas_esperados=[])
escenario("valorada de hace 5 días", lambda: (receta(1, "VALORADA", [(4, 5)], emision="2026-11-26"), venta_rx(1, 1, 5, 5, 2, 5000, 4, libro="ESTUPEFACIENTES", rec=1, item=11))[1], problemas_esperados=[])
escenario("valorada de hace 6 días", lambda: (receta(1, "VALORADA", [(4, 5)], emision="2026-11-25"), venta_rx(1, 1, 5, 5, 2, 5000, 4, libro="ESTUPEFACIENTES", rec=1, item=11))[1], problemas_esperados=["RECETA_VENCIDA"])
escenario("archivada para un estupefaciente", lambda: (receta(1, "ARCHIVADA", [(4, 5)]), venta_rx(1, 1, 5, 5, 2, 5000, 4, libro="ESTUPEFACIENTES", rec=1, item=11))[1], problemas_esperados=["RECETA_DE_TIPO_INSUFICIENTE"])

print("--- receta simple: antimicrobianos y productos con receta")
escenario("antimicrobiano sin receta", lambda: venta_rx(1, 1, 3, 3, 10, 1500, 1, 1), problemas_esperados=["LINEA_SIN_RECETA"])
escenario("antimicrobiano con receta simple", lambda: (receta(1, "SIMPLE", [(2, 10)]), venta_rx(1, 1, 3, 3, 10, 1500, 1, 1, item=11))[1], problemas_esperados=[])
escenario("antimicrobiano no va a libros", lambda: (receta(1, "SIMPLE", [(2, 10)]), venta_rx(1, 1, 3, 3, 10, 1500, 1, 1, item=11), check("  sin asientos", db.execute("SELECT count(*) FROM asiento_libro WHERE producto_id=3").fetchone()[0] == 0))[1], problemas_esperados=[])
escenario("antimicrobiano sin retirante", lambda: (receta(1, "SIMPLE", [(2, 10)]), venta_rx(1, 1, 3, 3, 10, 1500, 1, 1, item=11, retiro=False))[1], problemas_esperados=["RETIRANTE_FALTANTE"])
escenario("simple: último día válido (15 días)", lambda: (receta(1, "SIMPLE", [(2, 10)], emision="2026-11-16"), venta_rx(1, 1, 3, 3, 10, 1500, 1, 1, item=11))[1], problemas_esperados=[])
escenario("simple: un día vencida (15 días)", lambda: (receta(1, "SIMPLE", [(2, 10)], emision="2026-11-15"), venta_rx(1, 1, 3, 3, 10, 1500, 1, 1, item=11))[1], problemas_esperados=["RECETA_VENCIDA"])
escenario("producto de receta sin receta", lambda: venta_rx(1, 1, 2, 2, 5, 2000, 2), problemas_esperados=["LINEA_SIN_RECETA"])
escenario("producto de receta con receta", lambda: (receta(1, "SIMPLE", [(5, 10)]), venta_rx(1, 1, 2, 2, 5, 2000, 2, item=11))[1], problemas_esperados=[])
escenario("venta libre no pide receta ni retirante", lambda: venta_rx(1, 1, 1, 1, 5, 1000, 1, retiro=False), problemas_esperados=[])
escenario("retirante repetido", lambda: (venta_rx(1, 1, 1, 1, 5, 1000, 1), db.execute("INSERT INTO venta_retiro VALUES (1,'Otro','CI','1','OTRO')")), "unique")

print("--- venta confirmada de psicotrópico y reportes")
receta(90, "ARCHIVADA", [(3, 30)], medico="Dra. Salas", matricula="M-555", paciente="Juan Vaca", doc="998877")
venta_rx(90, 90, 4, 4, 10, 3000, 3, libro="PSICOTROPICOS", rec=90, item=901)
check("venta confirmada sin descuadres", problemas(90) == [])
k = db.execute("SELECT medico_nombre, medico_matricula, paciente_nombre, paciente_documento, retira_nombre, retira_documento, receta_tipo, codigo_archivo, cantidad_base, saldo_base FROM v_libro_kardex WHERE tipo='EGRESO_VENTA'").fetchone()
check(f"kardex con médico, paciente y retirante: {k}", k == ("Dra. Salas", "M-555", "Juan Vaca", "998877", "Luis Rojas", "7654321", "ARCHIVADA", "ARCH-90", -10, 90))
m = db.execute("SELECT periodo, ingresos, egresos_ventas, saldo_final FROM v_libro_informe_mensual WHERE libro='PSICOTROPICOS' AND producto_id=4 ORDER BY periodo").fetchall()
check(f"informe mensual: {m}", m == [("2026-11", 100, 0, 100), ("2026-12", 0, 10, 90)])

print("--- devoluciones sanitarias")
def devolver(did, venta, detalles, reembolso, neto):
    db.execute("INSERT INTO devolucion(id,venta_id,tipo,turno_id,usuario_id,motivo,neto_devuelto_centavos,reembolso_centavos,medio_pago_id,clave_operacion)"
               " VALUES (?,?,'DEVOLUCION',1,1,'cliente',?,?,1,?)", (did, venta, neto, reembolso, f"d{did}"))
    for n, (det, cant, vdl, lote, ubic) in enumerate(detalles, 1):
        ddid = did * 10 + n
        db.execute("INSERT INTO devolucion_detalle(id,devolucion_id,venta_detalle_id,cantidad,cantidad_base) VALUES (?,?,?,?,?)", (ddid, did, det, cant, cant))
        db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,referencia_tipo,referencia_id,clave_operacion,usuario_id,fecha_hora)"
                   " VALUES (?,?,?,'DEVOLUCION_CLIENTE',?,'DEVOLUCION_DETALLE',?,?,1,?)", (800 + ddid, lote, ubic, cant, ddid, f"md{ddid}", FECHA))
        db.execute("INSERT INTO devolucion_detalle_lote(devolucion_detalle_id,venta_detalle_lote_id,ubicacion_id,cantidad_base,movimiento_stock_id) VALUES (?,?,?,?,?)",
                   (ddid, vdl, ubic, cant, 800 + ddid))
    return venta

escenario("controlado devuelto a ubicación general", lambda: devolver(1, 90, [(901, 10, 9001, 4, 4)], 30000, 30000), "cuarentena o destrucción")
escenario("controlado devuelto a cuarentena sin asiento", lambda: devolver(1, 90, [(901, 10, 9001, 4, 2)], 30000, 30000), problemas_esperados=["LIBRO_FALTANTE_EN_DEVOLUCION"])
escenario("controlado devuelto a cuarentena con asiento", lambda: (devolver(1, 90, [(901, 10, 9001, 4, 2)], 30000, 30000),
          asiento("DEVOLUCION_CLIENTE", 4, 4, 10, 811, "PSICOTROPICOS"))[0] and 90, problemas_esperados=[])
def devuelto_y_destruido():
    devolver(1, 90, [(901, 10, 9001, 4, 2)], 30000, 30000)
    asiento("DEVOLUCION_CLIENTE", 4, 4, 10, 811, "PSICOTROPICOS")
    return 90
escenario("sale de cuarentena por traslado", lambda: (devuelto_y_destruido(), db.execute("INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (4,2,'TRASLADO',-10,'tr1',1,?)", (FECHA,))), "solo puede darse de baja")
def destruir():
    devuelto_y_destruido()
    db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,motivo,clave_operacion,usuario_id,fecha_hora) VALUES (820,4,2,'BAJA_DANO',-10,'destrucción','b820',1,?)", (FECHA,))
    asiento("BAJA", 4, 4, -10, 820, "PSICOTROPICOS", doc="ACTA-DEST-1")
    return 90
escenario("baja para destrucción con acta", destruir, problemas_esperados=[])
escenario("baja sin acta", lambda: (devuelto_y_destruido(), db.execute("INSERT INTO movimiento_stock(id,lote_id,ubicacion_id,tipo,cantidad,motivo,clave_operacion,usuario_id,fecha_hora) VALUES (820,4,2,'BAJA_DANO',-10,'destrucción','b820',1,?)", (FECHA,)),
                                    asiento("BAJA", 4, 4, -10, 820, "PSICOTROPICOS", doc="")), "check")
escenario("el libro cuadra con el stock tras destruir", lambda: (destruir(), check("  libro = stock", db.execute("SELECT count(*) FROM v_libro_descuadre").fetchone()[0] == 0)), problemas_esperados=None)

receta(91, "SIMPLE", [(6, 3)])
venta_rx(91, 91, 6, 6, 2, 9000, 2, item=911)
check("venta de producto de cadena de frío en regla", problemas(91) == [])
escenario("cadena de frío devuelta a ubicación general", lambda: devolver(2, 91, [(911, 2, 9101, 6, 4)], 18000, 18000), "cuarentena o destrucción")
escenario("cadena de frío devuelta a cuarentena", lambda: devolver(2, 91, [(911, 2, 9101, 6, 2)], 18000, 18000), problemas_esperados=[])
escenario("cadena de frío no vuelve a la venta", lambda: (devolver(2, 91, [(911, 2, 9101, 6, 2)], 18000, 18000), db.execute("INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (6,2,'TRASLADO',-2,'tr2',1,?)", (FECHA,))), "solo puede darse de baja")
escenario("cadena de frío se da de baja", lambda: (devolver(2, 91, [(911, 2, 9101, 6, 2)], 18000, 18000), db.execute("INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,motivo,clave_operacion,usuario_id,fecha_hora) VALUES (6,2,'BAJA_DANO',-2,'ruptura de frío','b2',1,?)", (FECHA,))))
venta_rx(92, 92, 1, 1, 3, 1000, 1)
escenario("producto común devuelto a ubicación sin venta (003)", lambda: devolver(3, 92, [(921, 3, 9201, 1, 4)], 3000, 3000), problemas_esperados=[])
escenario("producto común devuelto a cuarentena", lambda: devolver(3, 92, [(921, 3, 9201, 1, 2)], 3000, 3000), problemas_esperados=[])
escenario("producto común sale de cuarentena", lambda: (devolver(3, 92, [(921, 3, 9201, 1, 2)], 3000, 3000), db.execute("INSERT INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,clave_operacion,usuario_id,fecha_hora) VALUES (1,2,'TRASLADO',-3,'tr3',1,?)", (FECHA,))))

print("fallos:", fallos)
