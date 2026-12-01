import re, sqlite3, sys

sql = open(sys.argv[1], encoding="utf-8").read()
db = sqlite3.connect(":memory:", isolation_level=None)
db.execute("PRAGMA foreign_keys = ON")
db.execute("PRAGMA recursive_triggers = ON")
db.executescript(sql)

db.executescript("""
INSERT INTO usuario(id,nombre) VALUES (1,'prueba');
INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,categoria_control_id,unidad_base)
 VALUES (1,'P1','MEDICAMENTO','Demo',1,'tableta');
INSERT INTO presentacion(id,producto_id,nombre,factor) VALUES (1,1,'Tableta',1),(2,1,'Caja x100',100);
INSERT INTO ubicacion(id,nombre) VALUES (1,'Mostrador');
INSERT INTO ubicacion(id,nombre,permite_venta) VALUES (2,'Bajas',0);
INSERT INTO lote(id,producto_id,numero,fecha_vencimiento) VALUES
 (1,1,'A','2027-06-30'),(2,1,'B','2027-01-31'),(3,1,'V','2026-01-31');
""")

n = 0
def mov(lote, tipo, cant, ubi=1, motivo=None, clave=None, verbo="INSERT"):
    global n
    n += 1
    db.execute(f"{verbo} INTO movimiento_stock(lote_id,ubicacion_id,tipo,cantidad,motivo,clave_operacion,usuario_id,fecha_hora)"
               " VALUES (?,?,?,?,?,?,1,'2026-12-01 15:00:00')", (lote, ubi, tipo, cant, motivo, clave or f"k{n}"))

fallos = 0
def check(nombre, ok):
    global fallos
    fallos += not ok
    print(("OK   " if ok else "FALLA"), nombre)

def rechaza(nombre, fn):
    try:
        fn(); check(nombre, False)
    except sqlite3.DatabaseError as e:
        check(f"{nombre} -> {e}", True)

def saldo(l): return db.execute("SELECT cantidad FROM existencia WHERE lote_id=? AND ubicacion_id=1", (l,)).fetchone()[0]

mov(1, "COMPRA", 100, clave="c1"); mov(2, "COMPRA", 50); mov(3, "SALDO_INICIAL", 20)
mov(1, "VENTA", -10)
check("venta descuenta saldo existente", saldo(1) == 90)
rechaza("sobreventa", lambda: mov(1, "VENTA", -91))
check("sobreventa no deja movimiento", db.execute("SELECT SUM(cantidad) FROM movimiento_stock WHERE lote_id=1").fetchone()[0] == 90)
rechaza("reintento duplicado", lambda: mov(1, "COMPRA", 100, clave="c1"))
rechaza("REPLACE de movimiento", lambda: mov(1, "COMPRA", 5, clave="c1", verbo="INSERT OR REPLACE"))
rechaza("vender vencido", lambda: mov(3, "VENTA", -1))
db.execute("UPDATE lote SET estado='CUARENTENA' WHERE id=2")
rechaza("vender en cuarentena", lambda: mov(2, "VENTA", -1))
db.execute("UPDATE lote SET estado='DISPONIBLE' WHERE id=2")
rechaza("signo incorrecto", lambda: mov(1, "VENTA", 1))
rechaza("ajuste sin motivo", lambda: mov(1, "AJUSTE", -1))
rechaza("editar movimiento", lambda: db.execute("UPDATE movimiento_stock SET cantidad=1 WHERE id=1"))
rechaza("borrar movimiento", lambda: db.execute("DELETE FROM movimiento_stock WHERE id=1"))
rechaza("cambiar factor", lambda: db.execute("UPDATE presentacion SET factor=50 WHERE id=2"))
rechaza("dos presentaciones base", lambda: db.execute("INSERT INTO presentacion(producto_id,nombre,factor) VALUES (1,'Otra',1)"))
rechaza("lote sin vencimiento", lambda: db.execute("INSERT INTO lote(producto_id,numero) VALUES (1,'X')"))
rechaza("fecha imposible", lambda: db.execute("INSERT INTO lote(producto_id,numero,fecha_vencimiento) VALUES (1,'Y','2027-02-30')"))
rechaza("cambiar vencimiento usado", lambda: db.execute("UPDATE lote SET fecha_vencimiento='2028-01-01' WHERE id=1"))
rechaza("cambiar unidad base", lambda: db.execute("UPDATE producto SET unidad_base='caja' WHERE id=1"))

q = "\n".join(l[3:] for l in sql.split("-- Parámetros: :producto_id y :hoy (fecha local).")[1].splitlines() if l.startswith("-- "))
filas = db.execute(q, {"producto_id": 1, "hoy": "2026-12-01"}).fetchall()
check("FEFO ordena y excluye vencidos", [f[2] for f in filas] == ["B", "A"])
print("fallos:", fallos)

print("--- corrección de lote")
rechaza("número de lote duplicado", lambda: db.execute("INSERT INTO lote(producto_id,numero,fecha_vencimiento) VALUES (1,'a','2028-01-01')"))
rechaza("anular lote con saldo", lambda: db.execute("UPDATE lote SET estado='ANULADO' WHERE id=1"))
mov(1, "AJUSTE", -90, motivo="vencimiento mal registrado")
db.execute("UPDATE lote SET estado='ANULADO' WHERE id=1")
db.execute("INSERT INTO lote(id,producto_id,numero,fecha_vencimiento) VALUES (9,1,'A','2028-01-01')")
check("se registra de nuevo el lote corregido", True)
rechaza("movimiento en lote anulado", lambda: mov(1, "COMPRA", 1))
rechaza("reactivar lote anulado", lambda: db.execute("UPDATE lote SET estado='DISPONIBLE' WHERE id=1"))
print("fallos totales:", fallos)

print("--- laboratorio, línea y proveedor")
db.executescript("""
INSERT INTO laboratorio(id,nombre) VALUES (1,'Lab A'),(2,'Lab B');
INSERT INTO linea(id,laboratorio_id,nombre) VALUES (1,1,'Pediátrica'),(2,2,'Dermatológica');
INSERT INTO proveedor(id,nombre,nit) VALUES (1,'Droguería Sur','1001'),(2,'Distribuidora Norte','1002');
""")
def rech(nombre, sql, msg):
    try:
        db.execute(sql); check(nombre + " (debía rechazarse)", False)
    except sqlite3.DatabaseError as e:
        check(f"{nombre} -> {e}", msg.lower() in str(e).lower())
def acep(nombre, sql):
    try:
        db.execute(sql); check(nombre, True)
    except sqlite3.DatabaseError as e:
        check(f"{nombre} -> {e}", False)
acep("producto con línea de su laboratorio", "INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,laboratorio_id,linea_id,categoria_control_id,unidad_base) VALUES (11,'LN1','MEDICAMENTO','Jarabe',1,1,1,'frasco')")
acep("producto sin línea", "INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,laboratorio_id,categoria_control_id,unidad_base) VALUES (12,'LN2','MEDICAMENTO','Crema',1,1,'tubo')")
rech("producto con línea de otro laboratorio", "INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,laboratorio_id,linea_id,categoria_control_id,unidad_base) VALUES (13,'LN3','MEDICAMENTO','X',1,2,1,'frasco')", "no pertenece")
rech("producto con línea y sin laboratorio", "INSERT INTO producto(id,codigo_interno,tipo,nombre_comercial,linea_id,categoria_control_id,unidad_base) VALUES (13,'LN3','MEDICAMENTO','X',1,1,'frasco')", "no pertenece")
rech("cambiar el laboratorio de un producto con línea", "UPDATE producto SET laboratorio_id=2 WHERE id=11", "no pertenece")
rech("cambiar el laboratorio de una línea en uso", "UPDATE linea SET laboratorio_id=2 WHERE id=1", "no se puede cambiar")
rech("línea repetida en el laboratorio", "INSERT INTO linea(laboratorio_id,nombre) VALUES (1,'pediátrica')", "unique")
acep("misma línea en otro laboratorio", "INSERT INTO linea(laboratorio_id,nombre) VALUES (2,'Pediátrica')")
acep("proveedor que es un laboratorio", "INSERT INTO proveedor(id,nombre,laboratorio_id) VALUES (3,'Lab A directo',1)")
rech("dos proveedores del mismo laboratorio", "INSERT INTO proveedor(id,nombre,laboratorio_id) VALUES (4,'Lab A otro',1)", "unique")
rech("NIT de proveedor repetido", "INSERT INTO proveedor(id,nombre,nit) VALUES (5,'Otra','1001')", "unique")
acep("proveedores sin NIT", "INSERT INTO proveedor(id,nombre) VALUES (6,'Sin NIT 1'),(7,'Sin NIT 2')")
acep("producto con dos proveedores", "INSERT INTO producto_proveedor(producto_id,proveedor_id,codigo_proveedor) VALUES (11,1,'A-1'),(11,2,'B-9')")
rech("proveedor repetido en el producto", "INSERT INTO producto_proveedor(producto_id,proveedor_id) VALUES (11,1)", "unique")
rech("código del proveedor repetido", "INSERT INTO producto_proveedor(producto_id,proveedor_id,codigo_proveedor) VALUES (12,1,'A-1')", "unique")
acep("mismo código en otro proveedor", "INSERT INTO producto_proveedor(producto_id,proveedor_id,codigo_proveedor) VALUES (12,2,'A-1')")
acep("costo con presentación y fecha", "INSERT INTO presentacion(id,producto_id,nombre,factor,se_compra) VALUES (91,12,'Caja x12',12,1)")
acep("costo de referencia", "UPDATE producto_proveedor SET presentacion_id=91, ultimo_costo_centavos=5000, ultimo_costo_fecha='2026-12-01' WHERE producto_id=12 AND proveedor_id=2")
rech("costo sin presentación", "INSERT INTO producto_proveedor(producto_id,proveedor_id,ultimo_costo_centavos,ultimo_costo_fecha) VALUES (12,1,100,'2026-12-01')", "check")
rech("presentación de otro producto", "INSERT INTO producto_proveedor(producto_id,proveedor_id,presentacion_id) VALUES (11,3,91)", "no pertenece")
print("fallos totales:", fallos)
