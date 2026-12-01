import sqlite3, sys

db = sqlite3.connect(":memory:", isolation_level=None)
db.execute("PRAGMA foreign_keys = ON")
db.execute("PRAGMA recursive_triggers = ON")
for ruta in sys.argv[1:]:
    db.executescript(open(ruta, encoding="utf-8").read())

db.executescript("""
INSERT INTO usuario(id,nombre) VALUES (1,'prueba');
INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,categoria_control_id,unidad_base)
 VALUES (1,'P1','MEDICAMENTO','Demo',1,'tableta');
INSERT INTO presentacion(id,producto_id,nombre,factor) VALUES (1,1,'Tableta',1);
INSERT INTO lote(id,producto_id,numero,fecha_vencimiento) VALUES (1,1,'A','2027-06-30'),(2,1,'B','2027-01-31');
INSERT INTO cliente(id,tipo_documento,numero_documento,nombre) VALUES (1,'CI','1','Uno'),(2,'CI','2','Dos');
INSERT INTO cuenta_puntos(id,cliente_id) VALUES (1,1),(2,2);
""")

fallos = 0
def check(nombre, ok):
    global fallos
    fallos += not ok
    print(("OK   " if ok else "FALLA"), nombre)

def rechaza(nombre, sql):
    try:
        db.execute(sql); check(nombre, False)
    except sqlite3.DatabaseError as e:
        check(f"{nombre} -> {e}", True)

def acepta(nombre, sql):
    try:
        db.execute(sql); check(nombre, True)
    except sqlite3.DatabaseError as e:
        check(f"{nombre} -> {e}", False)

def mp(id, tipo, puntos, cuenta=1, vence="NULL", motivo="NULL"):
    return ("INSERT INTO movimiento_puntos(id,cuenta_id,tipo,puntos,vence_el,programa_id,motivo,clave_operacion,usuario_id,fecha_hora)"
            f" VALUES ({id},{cuenta},'{tipo}',{puntos},{vence},1,{motivo},'k{id}',1,'2026-12-01 15:00:00')")
def asig(c, d, p): return f"INSERT INTO asignacion_puntos VALUES ({c},{d},{p})"
def disponible_saldo(): return db.execute("SELECT sum(puntos) FROM movimiento_puntos WHERE cuenta_id=1").fetchone()[0]

print("--- configuración inicial")
fila = db.execute("SELECT centavos_por_punto,valor_punto_centavos,max_canje_pb,dias_vencimiento,permite_saldo_negativo FROM programa_puntos").fetchone()
check("valores iniciales", fila == (1000, 10, 5000, 365, 1))
check("solo LIBRE acumula", db.execute("SELECT group_concat(c.codigo) FROM programa_categoria_acumula p JOIN categoria_control c ON c.id=p.categoria_control_id").fetchone()[0] == "LIBRE")
rechaza("editar configuración", "UPDATE programa_puntos SET valor_punto_centavos=20")

print("--- puntos")
acepta("acumular 100", mp(1, "ACUMULACION", 100, vence="'2027-12-01'"))
acepta("crédito ya vencido 50", mp(2, "ACUMULACION", 50, vence="'2026-11-30'"))
rechaza("canje no usa puntos vencidos", mp(3, "CANJE", -101))
acepta("canje de 80", mp(4, "CANJE", -80))
acepta("asignar canje", asig(1, 4, 80))
rechaza("segundo canje sin saldo", mp(5, "CANJE", -21))
rechaza("asignar más que el restante", asig(1, 4, 1))
acepta("reverso deja deuda", mp(6, "REVERSO_ACUMULACION", -100))
acepta("reverso consume lo restante del crédito", asig(1, 6, 20))
acepta("vencimiento", mp(7, "VENCIMIENTO", -50))
acepta("asignar vencimiento", asig(2, 7, 50))
check("saldo negativo -80", disponible_saldo() == -80)
rechaza("canjear con deuda", mp(8, "CANJE", -1))
acepta("nueva acumulación 90", mp(9, "ACUMULACION", 90, vence="'2027-12-01'"))
acepta("el crédito nuevo cubre la deuda", asig(9, 6, 80))
rechaza("canje mayor que el neto", mp(10, "CANJE", -11))
acepta("canje del neto", mp(11, "CANJE", -10))
acepta("crédito en otra cuenta", mp(12, "ACUMULACION", 5, cuenta=2))
rechaza("asignar entre cuentas", asig(12, 11, 5))
rechaza("ajuste sin motivo", mp(13, "AJUSTE", 5))
rechaza("editar movimiento de puntos", "UPDATE movimiento_puntos SET puntos=999 WHERE id=1")
rechaza("borrar asignación", "DELETE FROM asignacion_puntos")

print("--- promociones y descuentos")
def promo(id, tipo, pb="NULL", monto="NULL", lleva="NULL", paga="NULL", combo="NULL"):
    return ("INSERT INTO promocion(id,nombre,tipo,porcentaje_pb,monto_centavos,lleva,paga,precio_combo_centavos,vigente_desde)"
            f" VALUES ({id},'p','{tipo}',{pb},{monto},{lleva},{paga},{combo},'2026-01-01')")
acepta("porcentaje", promo(1, "PORCENTAJE", pb=1000))
acepta("vencimiento de lote", promo(2, "VENCIMIENTO_LOTE", pb=3000))
acepta("monto fijo", promo(3, "MONTO_FIJO", monto=500))
acepta("3x2 (Fase 2)", promo(4, "NXM", lleva=3, paga=2))
acepta("combo (Fase 2)", promo(5, "COMBO", combo=2500))
rechaza("porcentaje con monto", promo(6, "PORCENTAJE", pb=1000, monto=5))
rechaza("3x2 incompleto", promo(7, "NXM", lleva=3))
rechaza("vencimiento sin beneficio", promo(8, "VENCIMIENTO_LOTE"))
acepta("alcance por lote", "INSERT INTO promocion_alcance(promocion_id,lote_id) VALUES (2,2)")
rechaza("vencimiento sin lote", "INSERT INTO promocion_alcance(promocion_id,producto_id) VALUES (2,1)")
rechaza("monto fijo sin presentación", "INSERT INTO promocion_alcance(promocion_id,producto_id) VALUES (3,1)")
rechaza("alcance doble", "INSERT INTO promocion_alcance(promocion_id,producto_id,lote_id) VALUES (1,1,1)")

def desc(venta, det, origen, lote="NULL", promo_id="NULL", mov="NULL", motivo="NULL"):
    return ("INSERT INTO descuento_aplicado(venta_id,venta_detalle_id,lote_id,origen,promocion_id,movimiento_puntos_id,descripcion,monto_centavos,motivo,usuario_id)"
            f" VALUES ({venta},{det},{lote},'{origen}',{promo_id},{mov},'d',100,{motivo},1)")
acepta("promo en tramo lote 2", desc(1, 1, "PROMOCION", lote=2, promo_id=2))
acepta("otra promo en tramo lote 1", desc(1, 1, "PROMOCION", lote=1, promo_id=1))
rechaza("dos promos en el mismo tramo", desc(1, 1, "PROMOCION", lote=2, promo_id=1))
rechaza("manual sobre línea con promo", desc(1, 1, "MANUAL", motivo="'m'"))
rechaza("manual global con promos", desc(1, "NULL", "MANUAL", motivo="'m'"))
acepta("manual en otra línea", desc(1, 2, "MANUAL", motivo="'m'"))
rechaza("manual sin motivo", desc(2, 1, "MANUAL"))
acepta("puntos al final", desc(1, "NULL", "PUNTOS", mov=11))
rechaza("segundo canje en la venta", desc(1, "NULL", "PUNTOS", mov=4))
acepta("manual global", desc(3, "NULL", "MANUAL", motivo="'m'"))
rechaza("promo tras manual global", desc(3, 1, "PROMOCION", promo_id=1))
rechaza("cambiar promoción usada", "UPDATE promocion SET porcentaje_pb=5000 WHERE id=1")
acepta("desactivar promoción usada", "UPDATE promocion SET activo=0 WHERE id=1")
print("fallos:", fallos)
