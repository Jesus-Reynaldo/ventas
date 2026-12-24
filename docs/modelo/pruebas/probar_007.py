import sqlite3, sys

db = sqlite3.connect(":memory:", isolation_level=None)
db.execute("PRAGMA foreign_keys = ON")
db.execute("PRAGMA recursive_triggers = ON")
for ruta in sys.argv[1:]:
    db.executescript(open(ruta, encoding="utf-8").read())
fallos = 0

def check(nombre, ok):
    global fallos
    fallos += not ok
    print(("OK   " if ok else "FALLA"), nombre)

def rechaza(nombre, sql, msg=None, base=None, args=()):
    d = base or db
    try:
        d.execute(sql, args)
        check(nombre + " (debía rechazarse)", False)
    except sqlite3.DatabaseError as e:
        check(f"{nombre} -> {e}", msg is None or msg.lower() in str(e).lower())

def acepta(nombre, sql, base=None, args=()):
    d = base or db
    try:
        d.execute(sql, args)
        check(nombre, True)
    except sqlite3.DatabaseError as e:
        check(f"{nombre} -> {e}", False)

def uno(sql, args=(), base=None):
    return (base or db).execute(sql, args).fetchone()[0]

HASH = "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHQ$aGFzaGhhc2hoYXNo"

print("--- roles y permisos iniciales")
check("cuatro roles de sistema", [r[0] for r in db.execute("SELECT codigo FROM rol WHERE es_sistema=1 ORDER BY codigo")] == ["ADMINISTRADOR", "CAJERO", "REGENTE", "SUPERVISOR"])
check("el administrador no recibe permisos solo_regente",
      uno("SELECT count(*) FROM rol_permiso rp JOIN permiso p ON p.codigo=rp.permiso WHERE rp.rol='ADMINISTRADOR' AND p.solo_regente=1") == 0)
check("el regente recibe todos los solo_regente",
      uno("SELECT count(*) FROM permiso WHERE solo_regente=1") == uno("SELECT count(*) FROM rol_permiso rp JOIN permiso p ON p.codigo=rp.permiso WHERE rp.rol='REGENTE' AND p.solo_regente=1"))
check("el cajero puede vender pero no gestionar usuarios",
      uno("SELECT count(*) FROM rol_permiso WHERE rol='CAJERO' AND permiso='venta.vender'") == 1
      and uno("SELECT count(*) FROM rol_permiso WHERE rol='CAJERO' AND permiso='usuarios.gestionar'") == 0)
check("la autorización de ingreso de controlados es del regente",
      uno("SELECT group_concat(rol) FROM rol_permiso WHERE permiso='compras.autorizar_controlados'") == "REGENTE")

print("--- usuarios y roles")
acepta("usuario con rol por defecto (CAJERO)", "INSERT INTO usuario(id,nombre) VALUES (1,'cajero uno')")
check("el rol por defecto es CAJERO", uno("SELECT rol FROM usuario WHERE id=1") == "CAJERO")
rechaza("usuario con rol inexistente", "INSERT INTO usuario(id,nombre,rol) VALUES (2,'x','FANTASMA')", "no existe")
rechaza("cambiar a un rol inexistente", "UPDATE usuario SET rol='FANTASMA' WHERE id=1", "no existe")
rechaza("regente sin matrícula", "INSERT INTO usuario(id,nombre,rol) VALUES (3,'reg','REGENTE')", "matrícula")
rechaza("regente con matrícula en blanco", "INSERT INTO usuario(id,nombre,rol,matricula_profesional) VALUES (3,'reg','REGENTE','  ')", "matrícula")
acepta("regente con matrícula", "INSERT INTO usuario(id,nombre,rol,matricula_profesional) VALUES (3,'reg','REGENTE','M-1234')")
rechaza("quitar la matrícula a un regente activo", "UPDATE usuario SET matricula_profesional=NULL WHERE id=3", "matrícula")
rechaza("pasar a regente sin matrícula", "UPDATE usuario SET rol='REGENTE' WHERE id=1", "matrícula")
acepta("regente inactivo sin matrícula", "INSERT INTO usuario(id,nombre,rol,activo) VALUES (4,'ex regente','REGENTE',0)")
rechaza("login con caracteres inválidos", "UPDATE usuario SET login='a b' WHERE id=1", "check")
rechaza("login demasiado corto", "UPDATE usuario SET login='ab' WHERE id=1", "check")
acepta("login válido", "UPDATE usuario SET login='Caja.Uno' WHERE id=1")
rechaza("login repetido sin distinguir mayúsculas", "INSERT INTO usuario(id,nombre,login) VALUES (5,'otro','caja.uno')", "unique")
rechaza("contraseña guardada en claro", "UPDATE usuario SET clave_hash='secreto123' WHERE id=1", "check")
acepta("contraseña como PHC de Argon2id", "UPDATE usuario SET clave_hash=?, debe_cambiar_clave=1 WHERE id=1", args=(HASH,))
rechaza("intentos fallidos negativos", "UPDATE usuario SET intentos_fallidos=-1 WHERE id=1", "check")
rechaza("borrar un usuario", "DELETE FROM usuario WHERE id=1", "se desactivan")

print("--- el último administrador")
acepta("administrador sin credenciales", "INSERT INTO usuario(id,nombre,rol) VALUES (10,'admin','ADMINISTRADOR')")
rechaza("desactivar al único administrador aunque aún no tenga contraseña", "UPDATE usuario SET activo=0 WHERE id=10", "al menos otro administrador")
db.execute("UPDATE usuario SET login='admin', clave_hash=? WHERE id=10", (HASH,))
rechaza("desactivar al único administrador con contraseña", "UPDATE usuario SET activo=0 WHERE id=10", "al menos otro administrador")
rechaza("cambiarle el rol al único administrador", "UPDATE usuario SET rol='CAJERO' WHERE id=10", "al menos otro administrador")
acepta("segundo administrador sin contraseña", "INSERT INTO usuario(id,nombre,rol,login) VALUES (11,'admin2','ADMINISTRADOR','admin2')")
rechaza("un administrador sin contraseña no cuenta como respaldo", "UPDATE usuario SET activo=0 WHERE id=10", "al menos otro administrador")
db.execute("UPDATE usuario SET clave_hash=? WHERE id=11", (HASH,))
acepta("con otro administrador completo se puede desactivar el primero", "UPDATE usuario SET activo=0 WHERE id=10")
db.execute("UPDATE usuario SET activo=1 WHERE id=10")

print("--- gestión de roles")
rechaza("código de rol en minúsculas", "INSERT INTO rol(codigo,nombre) VALUES ('auxiliar','Auxiliar')", "check")
rechaza("código de rol con espacio", "INSERT INTO rol(codigo,nombre) VALUES ('AUX 1','Auxiliar')", "check")
acepta("rol propio", "INSERT INTO rol(codigo,nombre) VALUES ('AUXILIAR','Auxiliar de farmacia')")
rechaza("borrar un rol", "DELETE FROM rol WHERE codigo='AUXILIAR'", "se desactivan")
rechaza("renombrar el código de un rol", "UPDATE rol SET codigo='OTRO' WHERE codigo='AUXILIAR'", "no se modifican")
rechaza("quitar la condición de sistema", "UPDATE rol SET es_sistema=0 WHERE codigo='CAJERO'", "no se modifican")
rechaza("desactivar un rol de sistema", "UPDATE rol SET activo=0 WHERE codigo='SUPERVISOR'", "sistema o con usuarios")
db.execute("INSERT INTO usuario(id,nombre,rol) VALUES (20,'aux','AUXILIAR')")
rechaza("desactivar un rol con usuarios activos", "UPDATE rol SET activo=0 WHERE codigo='AUXILIAR'", "sistema o con usuarios")
db.execute("UPDATE usuario SET activo=0 WHERE id=20")
acepta("desactivar un rol sin usuarios activos", "UPDATE rol SET activo=0 WHERE codigo='AUXILIAR'")
rechaza("asignar un rol inactivo", "INSERT INTO usuario(id,nombre,rol) VALUES (21,'x','AUXILIAR')", "no existe")
db.execute("UPDATE rol SET activo=1 WHERE codigo='AUXILIAR'")

print("--- permisos de un rol")
acepta("conceder un permiso común a un rol propio", "INSERT INTO rol_permiso(rol,permiso) VALUES ('AUXILIAR','stock.ver')")
rechaza("conceder un permiso solo_regente al cajero", "INSERT INTO rol_permiso(rol,permiso) VALUES ('CAJERO','libros.informes')", "solo puede asignarse")
rechaza("conceder un permiso solo_regente a un rol propio", "INSERT INTO rol_permiso(rol,permiso) VALUES ('AUXILIAR','catalogo.categoria_control')", "solo puede asignarse")
rechaza("conceder un permiso inexistente", "INSERT INTO rol_permiso(rol,permiso) VALUES ('AUXILIAR','volar')", "foreign key")
rechaza("conceder a un rol inexistente", "INSERT INTO rol_permiso(rol,permiso) VALUES ('NADIE','stock.ver')", "foreign key")
rechaza("duplicar una concesión", "INSERT INTO rol_permiso(rol,permiso) VALUES ('AUXILIAR','stock.ver')", "unique")
rechaza("quitarle al administrador la gestión de usuarios", "DELETE FROM rol_permiso WHERE rol='ADMINISTRADOR' AND permiso='usuarios.gestionar'", "conservar")
rechaza("quitarle al administrador la gestión de roles", "DELETE FROM rol_permiso WHERE rol='ADMINISTRADOR' AND permiso='roles.gestionar'", "conservar")
acepta("quitarle al administrador otro permiso", "DELETE FROM rol_permiso WHERE rol='ADMINISTRADOR' AND permiso='reportes.costos'")
db.execute("INSERT INTO rol_permiso(rol,permiso) VALUES ('ADMINISTRADOR','reportes.costos')")

print("--- permisos efectivos de un usuario")
permisos = lambda u: {r[0] for r in db.execute("SELECT permiso FROM v_permisos_usuario WHERE usuario_id=?", (u,))}
check("el cajero vende y no administra", "venta.vender" in permisos(1) and "usuarios.gestionar" not in permisos(1))
check("el regente tiene libros.informes", "libros.informes" in permisos(3))
check("un usuario inactivo no tiene permisos", permisos(4) == set() and permisos(20) == set())
check("el administrador no tiene libros.informes", "libros.informes" not in permisos(10))

print("--- topes de descuento por rol (002)")
rechaza("tope para un rol inexistente", "INSERT INTO tope_descuento_rol(rol,max_manual_pb,puede_autorizar) VALUES ('FANTASMA',1000,1)", "no existe")
acepta("tope para el supervisor", "INSERT INTO tope_descuento_rol(rol,max_manual_pb,puede_autorizar) VALUES ('SUPERVISOR',2000,1)")

print("--- sesiones")
acepta("abrir una sesión", "INSERT INTO sesion(id,usuario_id,inicio) VALUES (1,1,'2026-12-01 12:00:00')")
rechaza("cerrar con fin anterior al inicio", "UPDATE sesion SET fin='2026-12-01 11:00:00', motivo_fin='CIERRE' WHERE id=1", "check")
rechaza("fin sin motivo", "UPDATE sesion SET fin='2026-12-01 13:00:00' WHERE id=1", "check")
rechaza("motivo inválido", "UPDATE sesion SET fin='2026-12-01 13:00:00', motivo_fin='X' WHERE id=1", "check")
acepta("cerrar la sesión", "UPDATE sesion SET fin='2026-12-01 13:00:00', motivo_fin='INACTIVIDAD' WHERE id=1")
rechaza("cerrar dos veces", "UPDATE sesion SET fin='2026-12-01 14:00:00', motivo_fin='CIERRE' WHERE id=1", "solo se cierra una vez")
rechaza("borrar una sesión", "DELETE FROM sesion WHERE id=1", "no se eliminan")
rechaza("sesión de un usuario inexistente", "INSERT INTO sesion(usuario_id) VALUES (999)", "foreign key")

print("--- auditoría")
acepta("login fallido sin usuario identificado", "INSERT INTO auditoria(accion,resultado,detalle) VALUES ('LOGIN_FALLIDO','DENEGADO','{\"login\":\"caja.uno\"}')")
acepta("acción denegada por falta de permiso", "INSERT INTO auditoria(usuario_id,accion,resultado,permiso) VALUES (1,'PRECIO_CAMBIAR','DENEGADO','catalogo.precios')")
acepta("cambio con autorizador", "INSERT INTO auditoria(usuario_id,accion,entidad,entidad_id,autorizado_por,detalle) VALUES (1,'DESCUENTO','venta',5,10,'{\"pb\":1500}')")
rechaza("detalle que no es JSON", "INSERT INTO auditoria(accion,detalle) VALUES ('X','no es json')", "check")
rechaza("autorizarse a sí mismo", "INSERT INTO auditoria(usuario_id,accion,autorizado_por) VALUES (1,'X',1)", "check")
rechaza("entidad_id sin entidad", "INSERT INTO auditoria(accion,entidad_id) VALUES ('X',3)", "check")
rechaza("resultado inválido", "INSERT INTO auditoria(accion,resultado) VALUES ('X','TAL VEZ')", "check")
rechaza("permiso inexistente", "INSERT INTO auditoria(accion,permiso) VALUES ('X','volar')", "foreign key")
rechaza("acción vacía", "INSERT INTO auditoria(accion) VALUES ('  ')", "check")
rechaza("editar la auditoría", "UPDATE auditoria SET accion='Y'", "no se edita")
rechaza("borrar la auditoría", "DELETE FROM auditoria", "no se elimina")

print("--- configuración de la farmacia")
check("una fila inicial sin configurar", uno("SELECT count(*) FROM config_farmacia") == 1 and uno("SELECT configurada FROM config_farmacia") == 0)
check("valores propuestos", db.execute("SELECT ancho_ticket_mm, respaldos_conservar, minutos_inactividad, max_intentos_clave, largo_minimo_clave FROM config_farmacia").fetchone() == (80, 30, 10, 5, 6))
rechaza("segunda fila", "INSERT INTO config_farmacia(id,nombre_comercial) VALUES (2,'Otra')", "check")
rechaza("borrar la configuración", "DELETE FROM config_farmacia", "no se elimina")
rechaza("ancho de ticket inválido", "UPDATE config_farmacia SET ancho_ticket_mm=70", "check")
rechaza("conservar menos de una semana de respaldos", "UPDATE config_farmacia SET respaldos_conservar=3", "check")
rechaza("nombre en blanco", "UPDATE config_farmacia SET nombre_comercial=' '", "check")
rechaza("contraseña mínima absurda", "UPDATE config_farmacia SET largo_minimo_clave=1", "check")
acepta("configurar la farmacia", "UPDATE config_farmacia SET configurada=1, nombre_comercial='Farmacia Central', ruta_respaldos='D:/respaldos', ancho_ticket_mm=58")

print("--- lista de preparación")
problemas = lambda nivel: {r[0] for r in db.execute("SELECT problema FROM v_preparacion WHERE nivel=?", (nivel,))}
check("faltan punto de venta, ubicación y configuración fiscal", problemas("ERROR") == {"SIN_PUNTO_DE_VENTA", "SIN_UBICACION_DE_VENTA", "SIN_CONFIGURACION_FISCAL"})
db.executescript("""
INSERT INTO punto_venta(id,nombre) VALUES (1,'Caja 1');
INSERT INTO ubicacion(id,nombre) VALUES (1,'Mostrador');
INSERT INTO config_fiscal(vigente_desde,modo_facturacion,creado_por) VALUES ('2026-01-01 00:00:00','SIN_FACTURA',10);
""")
check("sin errores bloqueantes", problemas("ERROR") == set())
check("aviso: el regente aún no tiene contraseña (hay tope de descuento del supervisor)", problemas("AVISO") == {"SIN_REGENTE_ACTIVO"})
db.execute("UPDATE usuario SET login='regente', clave_hash=? WHERE id=3", (HASH,))
check("con regente activo desaparece el aviso", "SIN_REGENTE_ACTIVO" not in problemas("AVISO"))

print("--- migración sobre una base con usuarios anteriores")
d2 = sqlite3.connect(":memory:", isolation_level=None)
d2.execute("PRAGMA foreign_keys = ON"); d2.execute("PRAGMA recursive_triggers = ON")
for ruta in sys.argv[1:-1]:
    d2.executescript(open(ruta, encoding="utf-8").read())
d2.execute("INSERT INTO usuario(id,nombre,rol) VALUES (1,'auditor externo','AUDITOR'), (2,'cajero','CAJERO')")
d2.executescript(open(sys.argv[-1], encoding="utf-8").read())
check("el rol que ya usaba un usuario se conserva", d2.execute("SELECT nombre, es_sistema FROM rol WHERE codigo='AUDITOR'").fetchone() == ("AUDITOR", 0))
check("sin permisos hasta que se le asignen", d2.execute("SELECT count(*) FROM rol_permiso WHERE rol='AUDITOR'").fetchone()[0] == 0)
check("el usuario sigue válido y puede cambiar de rol", d2.execute("UPDATE usuario SET rol='CAJERO' WHERE id=1").rowcount == 1)

print("fallos:", fallos)
