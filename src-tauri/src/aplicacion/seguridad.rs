//! Autenticación, permisos y autorización (módulo 007).
//!
//! La base garantiza roles existentes, el último administrador, el formato del hash y que el
//! historial no se edite. Lo que depende de quién tiene la sesión abierta se decide aquí:
//! contraseñas (Argon2id), bloqueo por intentos, permisos por acción y autorización de otro usuario.

use super::auditoria::{self, Evento};
use super::escritura;
use crate::error::{ErrorApp, Resultado};
use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsuarioSesion {
    pub id: i64,
    pub sesion_id: i64,
    pub nombre: String,
    pub login: String,
    pub rol: String,
    pub debe_cambiar_clave: bool,
    pub permisos: BTreeSet<String>,
}

pub struct Politica {
    pub largo_minimo: usize,
    pub max_intentos: i64,
    pub minutos_bloqueo: i64,
    pub minutos_inactividad: i64,
}

pub fn politica(c: &Connection) -> Resultado<Politica> {
    Ok(c.query_row(
        "SELECT largo_minimo_clave, max_intentos_clave, minutos_bloqueo_clave, minutos_inactividad FROM config_farmacia WHERE id = 1",
        [],
        |f| Ok(Politica { largo_minimo: f.get::<_, i64>(0)? as usize, max_intentos: f.get(1)?, minutos_bloqueo: f.get(2)?, minutos_inactividad: f.get(3)? }),
    )?)
}

pub fn hash_clave(clave: &str) -> Resultado<String> {
    let sal = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(clave.as_bytes(), &sal)
        .map(|h| h.to_string())
        .map_err(|e| ErrorApp::Bd(format!("hash: {e}")))
}

fn clave_correcta(hash: &str, clave: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(clave.as_bytes(), &h).is_ok())
}

/// U7: largo mínimo según la configuración.
pub fn validar_clave_nueva(c: &Connection, clave: &str) -> Resultado<()> {
    let min = politica(c)?.largo_minimo;
    if clave.chars().count() < min {
        return Err(ErrorApp::Validacion(format!("La contraseña debe tener al menos {min} caracteres")));
    }
    if clave.chars().count() > 128 {
        return Err(ErrorApp::Validacion("La contraseña es demasiado larga".into()));
    }
    Ok(())
}

pub fn permisos_de(c: &Connection, usuario_id: i64) -> Resultado<BTreeSet<String>> {
    let mut st = c.prepare("SELECT permiso FROM v_permisos_usuario WHERE usuario_id = ?")?;
    let v = st.query_map([usuario_id], |f| f.get::<_, String>(0))?.collect::<Result<BTreeSet<_>, _>>()?;
    Ok(v)
}

/// P1: exige un permiso; si falta, deja una fila `DENEGADO` en la auditoría.
pub fn exigir(c: &Connection, usuario_id: i64, permiso: &str, ahora: &str) -> Resultado<()> {
    if permisos_de(c, usuario_id)?.contains(permiso) {
        return Ok(());
    }
    let mut e = Evento::nuevo(Some(usuario_id), "ACCION_DENEGADA");
    e.denegado = true;
    e.permiso = Some(permiso);
    auditoria::registrar(c, &e, ahora)?;
    Err(ErrorApp::SinPermiso { permiso: permiso.to_string() })
}

struct Fila {
    id: i64,
    nombre: String,
    login: String,
    rol: String,
    hash: Option<String>,
    activo: bool,
    debe_cambiar: bool,
    bloqueado_hasta: Option<String>,
    intentos: i64,
}

fn buscar_login(c: &Connection, login: &str) -> Resultado<Option<Fila>> {
    Ok(c.query_row(
        "SELECT id, nombre, login, rol, clave_hash, activo, debe_cambiar_clave, bloqueado_hasta, intentos_fallidos
         FROM usuario WHERE login = ? COLLATE NOCASE",
        [login.trim()],
        |f| Ok(Fila { id: f.get(0)?, nombre: f.get(1)?, login: f.get(2)?, rol: f.get(3)?, hash: f.get(4)?, activo: f.get(5)?,
                       debe_cambiar: f.get(6)?, bloqueado_hasta: f.get(7)?, intentos: f.get(8)? }),
    )
    .optional()?)
}

/// Minutos que faltan (redondeados hacia arriba) para que termine el bloqueo, o `None` si no está bloqueado.
fn minutos_restantes(c: &Connection, hasta: &Option<String>, ahora: &str) -> Resultado<Option<i64>> {
    let Some(h) = hasta else { return Ok(None) };
    let seg: i64 = c.query_row("SELECT cast(strftime('%s', ?) AS INTEGER) - cast(strftime('%s', ?) AS INTEGER)", params![h, ahora], |f| f.get(0))?;
    Ok(if seg > 0 { Some((seg + 59) / 60) } else { None })
}

/// Comprueba una contraseña con bloqueo y registro de intentos (S1). Devuelve el usuario si es correcta.
/// Toda la verificación ocurre en una transacción para que el contador no se pierda.
fn verificar(c: &mut Connection, login: &str, clave: &str, ahora: &str, accion_fallo: &str) -> Resultado<Fila> {
    let tx = escritura(c)?;
    let pol = politica(&tx)?;
    let fila = buscar_login(&tx, login)?;
    let resultado: Result<Fila, ErrorApp> = match fila {
        None => {
            auditoria::registrar(&tx, &Evento::nuevo(None, accion_fallo).detalle(json!({ "login": login.trim() })), ahora)?;
            // Se calcula igual un hash para que desconocer el login no sea más rápido que fallar la clave.
            let _ = hash_clave(clave);
            Err(ErrorApp::CredencialesInvalidas)
        }
        Some(u) => {
            if let Some(min) = minutos_restantes(&tx, &u.bloqueado_hasta, ahora)? {
                let mut e = Evento::nuevo(Some(u.id), accion_fallo).detalle(json!({ "motivo": "bloqueado" }));
                e.denegado = true;
                auditoria::registrar(&tx, &e, ahora)?;
                Err(ErrorApp::UsuarioBloqueado { minutos: min })
            } else if !u.activo || u.hash.as_deref().is_none_or(|h| !clave_correcta(h, clave)) {
                let intentos = u.intentos + 1;
                if intentos >= pol.max_intentos {
                    tx.execute(
                        "UPDATE usuario SET intentos_fallidos = 0, bloqueado_hasta = datetime(?, '+' || ? || ' minutes') WHERE id = ?",
                        params![ahora, pol.minutos_bloqueo, u.id],
                    )?;
                } else {
                    tx.execute("UPDATE usuario SET intentos_fallidos = ? WHERE id = ?", params![intentos, u.id])?;
                }
                let mut e = Evento::nuevo(Some(u.id), accion_fallo).detalle(json!({ "intentos": intentos, "bloqueado": intentos >= pol.max_intentos }));
                e.denegado = true;
                auditoria::registrar(&tx, &e, ahora)?;
                Err(ErrorApp::CredencialesInvalidas)
            } else {
                tx.execute("UPDATE usuario SET intentos_fallidos = 0, bloqueado_hasta = NULL WHERE id = ?", [u.id])?;
                Ok(u)
            }
        }
    };
    tx.commit()?; // el contador y la auditoría de un fallo se conservan aunque se devuelva el error
    resultado
}

pub fn iniciar_sesion(c: &mut Connection, login: &str, clave: &str, ahora: &str) -> Resultado<UsuarioSesion> {
    let u = verificar(c, login, clave, ahora, "LOGIN_FALLIDO")?;
    let tx = escritura(c)?;
    tx.execute("UPDATE usuario SET ultimo_acceso = ? WHERE id = ?", params![ahora, u.id])?;
    tx.execute("INSERT INTO sesion(usuario_id, inicio) VALUES (?, ?)", params![u.id, ahora])?;
    let sesion_id = tx.last_insert_rowid();
    auditoria::registrar(&tx, &Evento::nuevo(Some(u.id), "LOGIN").entidad("sesion", sesion_id), ahora)?;
    let permisos = permisos_de(&tx, u.id)?;
    tx.commit()?;
    Ok(UsuarioSesion { id: u.id, sesion_id, nombre: u.nombre, login: u.login, rol: u.rol, debe_cambiar_clave: u.debe_cambiar, permisos })
}

pub fn cerrar_sesion(c: &Connection, sesion_id: i64, motivo: &str, ahora: &str) -> Resultado<()> {
    // Una sesión se cierra una sola vez: si ya estaba cerrada no se hace nada.
    c.execute("UPDATE sesion SET fin = ?, motivo_fin = ? WHERE id = ? AND fin IS NULL", params![ahora, motivo, sesion_id])?;
    Ok(())
}

/// Vuelve a cargar los datos y permisos de una sesión abierta (los permisos pueden haber cambiado).
pub fn recargar(c: &Connection, usuario_id: i64, sesion_id: i64) -> Resultado<UsuarioSesion> {
    let (nombre, login, rol, debe, activo): (String, Option<String>, String, bool, bool) = c.query_row(
        "SELECT nombre, login, rol, debe_cambiar_clave, activo FROM usuario WHERE id = ?",
        [usuario_id],
        |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?, f.get(4)?)),
    )?;
    if !activo {
        return Err(ErrorApp::NoAutenticado);
    }
    Ok(UsuarioSesion { id: usuario_id, sesion_id, nombre, login: login.unwrap_or_default(), rol, debe_cambiar_clave: debe, permisos: permisos_de(c, usuario_id)? })
}

pub fn cambiar_clave(c: &mut Connection, usuario_id: i64, actual: &str, nueva: &str, ahora: &str) -> Resultado<()> {
    let login: String = c.query_row("SELECT coalesce(login,'') FROM usuario WHERE id = ?", [usuario_id], |f| f.get(0))?;
    verificar(c, &login, actual, ahora, "CAMBIO_CLAVE_FALLIDO")?;
    validar_clave_nueva(c, nueva)?;
    if actual == nueva {
        return Err(ErrorApp::Validacion("La contraseña nueva debe ser distinta de la actual".into()));
    }
    let hash = hash_clave(nueva)?;
    let tx = escritura(c)?;
    tx.execute("UPDATE usuario SET clave_hash = ?, debe_cambiar_clave = 0 WHERE id = ?", params![hash, usuario_id])?;
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "CLAVE_CAMBIADA").entidad("usuario", usuario_id), ahora)?;
    tx.commit()?;
    Ok(())
}

/// P6: autorizar es identificarse. Otro usuario escribe su login y contraseña y debe tener el permiso.
/// Devuelve su id para guardarlo en `autorizado_por`.
#[allow(dead_code)] // lo usan los descuentos manuales y la excepción FEFO (Fase 4)
pub fn autorizar(c: &mut Connection, solicitante_id: i64, login: &str, clave: &str, permiso: &str, ahora: &str) -> Resultado<i64> {
    let u = verificar(c, login, clave, ahora, "AUTORIZACION_FALLIDA")?;
    let motivo = if u.id == solicitante_id {
        Some("No puede autorizarse a sí mismo")
    } else if !permisos_de(c, u.id)?.contains(permiso) {
        Some("Ese usuario no tiene permiso para autorizar esta acción")
    } else {
        None
    };
    if let Some(m) = motivo {
        let mut e = Evento::nuevo(Some(solicitante_id), "AUTORIZACION_RECHAZADA");
        e.denegado = true;
        e.permiso = Some(permiso);
        e.autorizado_por = if u.id == solicitante_id { None } else { Some(u.id) };
        auditoria::registrar(c, &e, ahora)?;
        return Err(ErrorApp::Validacion(m.into()));
    }
    let mut e = Evento::nuevo(Some(solicitante_id), "AUTORIZACION");
    e.permiso = Some(permiso);
    e.autorizado_por = Some(u.id);
    auditoria::registrar(c, &e, ahora)?;
    Ok(u.id)
}

/// Autorización de un descuento manual: otro usuario se identifica y su rol debe poder autorizar
/// (`tope_descuento_rol.puede_autorizar`). Si el monto cabe en su tope lo vuelve a comprobar la base (003).
pub fn autorizar_descuento(c: &mut Connection, solicitante_id: i64, login: &str, clave: &str, ahora: &str) -> Resultado<i64> {
    let u = verificar(c, login, clave, ahora, "AUTORIZACION_FALLIDA")?;
    let puede: i64 = c
        .query_row("SELECT coalesce((SELECT puede_autorizar FROM tope_descuento_rol WHERE rol = ?), 0)", [&u.rol], |f| f.get(0))?;
    let motivo = if u.id == solicitante_id {
        Some("No puede autorizarse a sí mismo")
    } else if puede == 0 {
        Some("El rol de ese usuario no puede autorizar descuentos")
    } else {
        None
    };
    let mut e = Evento::nuevo(Some(solicitante_id), if motivo.is_some() { "AUTORIZACION_RECHAZADA" } else { "AUTORIZACION" });
    e.permiso = Some("descuento.manual");
    e.denegado = motivo.is_some();
    e.autorizado_por = (u.id != solicitante_id).then_some(u.id);
    auditoria::registrar(c, &e, ahora)?;
    match motivo {
        Some(m) => Err(ErrorApp::Validacion(m.into())),
        None => Ok(u.id),
    }
}

#[cfg(test)]
pub mod pruebas_apoyo {
    use super::*;
    use crate::aplicacion::inicio;

    pub fn base() -> Connection {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        c
    }

    pub fn crear_usuario(c: &Connection, id: i64, login: &str, rol: &str, clave: &str) {
        c.execute(
            "INSERT INTO usuario(id,nombre,rol,login,clave_hash,matricula_profesional) VALUES (?,?,?,?,?,?)",
            params![id, login, rol, login, hash_clave(clave).unwrap(), if rol == "REGENTE" { Some("M-1") } else { None }],
        )
        .unwrap();
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const T: &str = "2026-12-01 15:00:00";

    use super::pruebas_apoyo::{base, crear_usuario as crear};

    #[test]
    fn el_hash_no_es_la_clave_y_se_verifica() {
        let h = hash_clave("secreto1").unwrap();
        assert!(h.starts_with("$argon2id$") && !h.contains("secreto1"));
        assert!(clave_correcta(&h, "secreto1") && !clave_correcta(&h, "secreto2"));
        assert!(!clave_correcta("basura", "x"));
    }

    #[test]
    fn inicia_sesion_con_permisos_del_rol_y_registra_todo() {
        let mut c = base();
        crear(&c, 5, "caja1", "CAJERO", "clave-uno");
        let u = iniciar_sesion(&mut c, "CAJA1", "clave-uno", T).unwrap(); // el login no distingue mayúsculas
        assert_eq!((u.id, u.rol.as_str()), (5, "CAJERO"));
        assert!(u.permisos.contains("venta.vender") && !u.permisos.contains("usuarios.gestionar"));
        let n: i64 = c.query_row("SELECT count(*) FROM sesion WHERE usuario_id=5 AND fin IS NULL", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 1);
        let a: i64 = c.query_row("SELECT count(*) FROM auditoria WHERE accion='LOGIN' AND usuario_id=5", [], |f| f.get(0)).unwrap();
        assert_eq!(a, 1);
        let ult: String = c.query_row("SELECT ultimo_acceso FROM usuario WHERE id=5", [], |f| f.get(0)).unwrap();
        assert_eq!(ult, T);
        cerrar_sesion(&c, u.sesion_id, "CIERRE", "2026-12-01 16:00:00").unwrap();
        cerrar_sesion(&c, u.sesion_id, "CIERRE", "2026-12-01 17:00:00").unwrap(); // idempotente
    }

    #[test]
    fn login_desconocido_y_clave_mala_dan_el_mismo_error() {
        let mut c = base();
        crear(&c, 5, "caja1", "CAJERO", "clave-uno");
        assert_eq!(iniciar_sesion(&mut c, "nadie", "x", T).unwrap_err().codigo(), "CREDENCIALES_INVALIDAS");
        assert_eq!(iniciar_sesion(&mut c, "caja1", "mala", T).unwrap_err().codigo(), "CREDENCIALES_INVALIDAS");
        let sin_usuario: i64 = c.query_row("SELECT count(*) FROM auditoria WHERE accion='LOGIN_FALLIDO' AND usuario_id IS NULL", [], |f| f.get(0)).unwrap();
        assert_eq!(sin_usuario, 1, "el fallo sin usuario identificado también se registra");
    }

    #[test]
    fn se_bloquea_tras_los_intentos_y_se_libera_con_el_tiempo() {
        let mut c = base();
        crear(&c, 5, "caja1", "CAJERO", "clave-uno");
        for _ in 0..5 {
            assert_eq!(iniciar_sesion(&mut c, "caja1", "mala", T).unwrap_err().codigo(), "CREDENCIALES_INVALIDAS");
        }
        // Bloqueado: ni la clave correcta entra.
        let e = iniciar_sesion(&mut c, "caja1", "clave-uno", "2026-12-01 15:02:00").unwrap_err();
        assert!(matches!(e, ErrorApp::UsuarioBloqueado { minutos: 3 }), "{e:?}");
        iniciar_sesion(&mut c, "caja1", "clave-uno", "2026-12-01 15:05:01").unwrap();
        let (intentos, hasta): (i64, Option<String>) = c.query_row("SELECT intentos_fallidos, bloqueado_hasta FROM usuario WHERE id=5", [], |f| Ok((f.get(0)?, f.get(1)?))).unwrap();
        assert_eq!((intentos, hasta), (0, None));
    }

    #[test]
    fn un_acierto_reinicia_los_intentos() {
        let mut c = base();
        crear(&c, 5, "caja1", "CAJERO", "clave-uno");
        for _ in 0..4 { let _ = iniciar_sesion(&mut c, "caja1", "mala", T); }
        iniciar_sesion(&mut c, "caja1", "clave-uno", T).unwrap();
        for _ in 0..4 { let _ = iniciar_sesion(&mut c, "caja1", "mala", T); }
        iniciar_sesion(&mut c, "caja1", "clave-uno", T).unwrap();
    }

    #[test]
    fn un_usuario_inactivo_o_sin_clave_no_entra() {
        let mut c = base();
        crear(&c, 5, "caja1", "CAJERO", "clave-uno");
        c.execute("UPDATE usuario SET activo=0 WHERE id=5", []).unwrap();
        assert_eq!(iniciar_sesion(&mut c, "caja1", "clave-uno", T).unwrap_err().codigo(), "CREDENCIALES_INVALIDAS");
        c.execute("UPDATE usuario SET login='sinclave' WHERE id=1", []).unwrap();
        assert_eq!(iniciar_sesion(&mut c, "sinclave", "", T).unwrap_err().codigo(), "CREDENCIALES_INVALIDAS");
    }

    #[test]
    fn exigir_permiso_deja_rastro_de_lo_denegado() {
        let c = base();
        crear(&c, 5, "caja1", "CAJERO", "clave-uno");
        exigir(&c, 5, "venta.vender", T).unwrap();
        let e = exigir(&c, 5, "catalogo.precios", T).unwrap_err();
        assert!(matches!(&e, ErrorApp::SinPermiso { permiso } if permiso == "catalogo.precios"));
        let (res, perm): (String, String) = c.query_row("SELECT resultado, permiso FROM auditoria WHERE usuario_id=5", [], |f| Ok((f.get(0)?, f.get(1)?))).unwrap();
        assert_eq!((res.as_str(), perm.as_str()), ("DENEGADO", "catalogo.precios"));
        // Un rol desactivado pierde todos los permisos.
        c.execute("INSERT INTO rol(codigo,nombre) VALUES ('AUXILIAR','Aux')", []).unwrap();
        c.execute("INSERT INTO rol_permiso(rol,permiso) VALUES ('AUXILIAR','stock.ver')", []).unwrap();
        c.execute("INSERT INTO usuario(id,nombre,rol) VALUES (6,'aux','AUXILIAR')", []).unwrap();
        exigir(&c, 6, "stock.ver", T).unwrap();
        c.execute("DELETE FROM rol_permiso WHERE rol='AUXILIAR'", []).unwrap();
        assert!(exigir(&c, 6, "stock.ver", T).is_err());
    }

    #[test]
    fn cambiar_clave_exige_la_actual_y_la_politica() {
        let mut c = base();
        crear(&c, 5, "caja1", "CAJERO", "clave-uno");
        c.execute("UPDATE usuario SET debe_cambiar_clave=1 WHERE id=5", []).unwrap();
        assert_eq!(cambiar_clave(&mut c, 5, "mala", "nueva-clave", T).unwrap_err().codigo(), "CREDENCIALES_INVALIDAS");
        assert_eq!(cambiar_clave(&mut c, 5, "clave-uno", "corta", T).unwrap_err().codigo(), "VALIDACION");
        assert_eq!(cambiar_clave(&mut c, 5, "clave-uno", "clave-uno", T).unwrap_err().codigo(), "VALIDACION");
        cambiar_clave(&mut c, 5, "clave-uno", "nueva-clave", T).unwrap();
        assert!(!iniciar_sesion(&mut c, "caja1", "nueva-clave", T).unwrap().debe_cambiar_clave);
        assert!(iniciar_sesion(&mut c, "caja1", "clave-uno", T).is_err());
        // Nunca se guarda la contraseña en la auditoría.
        let det: Option<String> = c.query_row("SELECT group_concat(coalesce(detalle,'')) FROM auditoria", [], |f| f.get(0)).unwrap();
        assert!(!det.unwrap_or_default().contains("nueva-clave"));
    }

    #[test]
    fn autorizar_exige_otro_usuario_con_permiso() {
        let mut c = base();
        crear(&c, 5, "caja1", "CAJERO", "clave-uno");
        crear(&c, 6, "super", "SUPERVISOR", "clave-dos");
        crear(&c, 7, "caja2", "CAJERO", "clave-tres");
        assert_eq!(autorizar(&mut c, 5, "super", "clave-dos", "venta.anular", T).unwrap(), 6);
        // A sí mismo, sin permiso o con mala contraseña: no.
        assert!(autorizar(&mut c, 6, "super", "clave-dos", "venta.anular", T).is_err());
        assert!(autorizar(&mut c, 5, "caja2", "clave-tres", "venta.anular", T).is_err());
        assert_eq!(autorizar(&mut c, 5, "super", "mala", "venta.anular", T).unwrap_err().codigo(), "CREDENCIALES_INVALIDAS");
        let ok: i64 = c.query_row("SELECT count(*) FROM auditoria WHERE accion='AUTORIZACION' AND autorizado_por=6 AND usuario_id=5", [], |f| f.get(0)).unwrap();
        assert_eq!(ok, 1);
    }
}
