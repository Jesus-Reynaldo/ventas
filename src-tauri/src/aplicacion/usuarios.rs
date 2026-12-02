//! Gestión de usuarios y consulta de roles (U1 a U10). Los permisos se comprueban en el comando;
//! aquí solo van las restricciones propias de la operación y la auditoría.

use super::auditoria::{self, Evento};
use super::{escritura, requerir_texto, seguridad};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaUsuario {
    pub id: i64,
    pub nombre: String,
    pub login: Option<String>,
    pub rol: String,
    pub activo: bool,
    pub matricula_profesional: Option<String>,
    pub ultimo_acceso: Option<String>,
    pub bloqueado: bool,
}

pub fn listar(c: &Connection, ahora: &str) -> Resultado<Vec<FilaUsuario>> {
    let mut st = c.prepare(
        "SELECT id, nombre, login, rol, activo, matricula_profesional, ultimo_acceso,
                coalesce(bloqueado_hasta > ?, 0) FROM usuario ORDER BY activo DESC, nombre COLLATE NOCASE",
    )?;
    let v = st
        .query_map([ahora], |f| {
            Ok(FilaUsuario { id: f.get(0)?, nombre: f.get(1)?, login: f.get(2)?, rol: f.get(3)?, activo: f.get(4)?,
                             matricula_profesional: f.get(5)?, ultimo_acceso: f.get(6)?, bloqueado: f.get(7)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

pub struct NuevoUsuario<'a> {
    pub nombre: &'a str,
    pub login: &'a str,
    pub rol: &'a str,
    /// Contraseña temporal: el usuario deberá cambiarla al entrar (U8).
    pub clave_temporal: &'a str,
    pub matricula_profesional: Option<&'a str>,
}

pub fn crear(c: &mut Connection, actor_id: i64, u: &NuevoUsuario, ahora: &str) -> Resultado<i64> {
    requerir_texto(u.nombre, "El nombre")?;
    requerir_texto(u.login, "El usuario")?;
    seguridad::validar_clave_nueva(c, u.clave_temporal)?;
    let hash = seguridad::hash_clave(u.clave_temporal)?;
    let tx = escritura(c)?;
    tx.execute(
        "INSERT INTO usuario(nombre,login,rol,clave_hash,debe_cambiar_clave,matricula_profesional) VALUES (?,?,?,?,1,?)",
        params![u.nombre.trim(), u.login.trim(), u.rol, hash, u.matricula_profesional.map(str::trim).filter(|m| !m.is_empty())],
    )?;
    let id = tx.last_insert_rowid();
    auditoria::registrar(&tx, &Evento::nuevo(Some(actor_id), "USUARIO_CREADO").entidad("usuario", id).detalle(json!({ "login": u.login.trim(), "rol": u.rol })), ahora)?;
    tx.commit()?;
    Ok(id)
}

fn no_a_si_mismo(actor_id: i64, objetivo: i64, que: &str) -> Resultado<()> {
    if actor_id == objetivo {
        return Err(ErrorApp::Validacion(format!("No puede {que} a sí mismo; pídalo a otro administrador")));
    }
    Ok(())
}

pub fn cambiar_rol(c: &mut Connection, actor_id: i64, id: i64, rol: &str, matricula: Option<&str>, ahora: &str) -> Resultado<()> {
    no_a_si_mismo(actor_id, id, "cambiar el rol")?;
    let tx = escritura(c)?;
    let antes: String = tx
        .query_row("SELECT rol FROM usuario WHERE id = ?", [id], |f| f.get(0))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado(format!("usuario {id}")))?;
    match matricula.map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) => tx.execute("UPDATE usuario SET rol = ?, matricula_profesional = ? WHERE id = ?", params![rol, m, id])?,
        None => tx.execute("UPDATE usuario SET rol = ? WHERE id = ?", params![rol, id])?,
    };
    auditoria::registrar(&tx, &Evento::nuevo(Some(actor_id), "USUARIO_ROL_CAMBIADO").entidad("usuario", id).detalle(json!({ "antes": antes, "despues": rol })), ahora)?;
    tx.commit()?;
    Ok(())
}

pub fn cambiar_estado(c: &mut Connection, actor_id: i64, id: i64, activo: bool, ahora: &str) -> Resultado<()> {
    no_a_si_mismo(actor_id, id, if activo { "reactivarse" } else { "desactivarse" })?;
    let tx = escritura(c)?;
    let n = tx.execute("UPDATE usuario SET activo = ? WHERE id = ?", params![activo, id])?;
    if n == 0 {
        return Err(ErrorApp::NoEncontrado(format!("usuario {id}")));
    }
    // Un usuario desactivado no conserva sesiones abiertas.
    if !activo {
        tx.execute("UPDATE sesion SET fin = ?, motivo_fin = 'CAMBIO_USUARIO' WHERE usuario_id = ? AND fin IS NULL", params![ahora, id])?;
    }
    auditoria::registrar(&tx, &Evento::nuevo(Some(actor_id), if activo { "USUARIO_ACTIVADO" } else { "USUARIO_DESACTIVADO" }).entidad("usuario", id), ahora)?;
    tx.commit()?;
    Ok(())
}

pub fn restablecer_clave(c: &mut Connection, actor_id: i64, id: i64, temporal: &str, ahora: &str) -> Resultado<()> {
    no_a_si_mismo(actor_id, id, "restablecer la contraseña")?;
    seguridad::validar_clave_nueva(c, temporal)?;
    let hash = seguridad::hash_clave(temporal)?;
    let tx = escritura(c)?;
    let n = tx.execute(
        "UPDATE usuario SET clave_hash = ?, debe_cambiar_clave = 1, intentos_fallidos = 0, bloqueado_hasta = NULL WHERE id = ?",
        params![hash, id],
    )?;
    if n == 0 {
        return Err(ErrorApp::NoEncontrado(format!("usuario {id}")));
    }
    auditoria::registrar(&tx, &Evento::nuevo(Some(actor_id), "CLAVE_RESTABLECIDA").entidad("usuario", id), ahora)?;
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaRol {
    pub codigo: String,
    pub nombre: String,
    pub es_sistema: bool,
    pub activo: bool,
    pub permisos: Vec<String>,
}

pub fn listar_roles(c: &Connection) -> Resultado<Vec<FilaRol>> {
    let mut roles = c
        .prepare("SELECT codigo, nombre, es_sistema, activo FROM rol ORDER BY es_sistema DESC, codigo")?
        .query_map([], |f| Ok(FilaRol { codigo: f.get(0)?, nombre: f.get(1)?, es_sistema: f.get(2)?, activo: f.get(3)?, permisos: vec![] }))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut st = c.prepare("SELECT permiso FROM rol_permiso WHERE rol = ? ORDER BY permiso")?;
    for r in &mut roles {
        r.permisos = st.query_map([&r.codigo], |f| f.get(0))?.collect::<Result<Vec<_>, _>>()?;
    }
    Ok(roles)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::seguridad::pruebas_apoyo::{base, crear_usuario};

    const T: &str = "2026-12-01 15:00:00";

    #[test]
    fn crea_un_usuario_que_debe_cambiar_su_clave() {
        let mut c = base();
        crear_usuario(&c, 2, "admin", "ADMINISTRADOR", "clave-admin");
        let id = crear(&mut c, 2, &NuevoUsuario { nombre: "Ana", login: "ana", rol: "CAJERO", clave_temporal: "temporal1", matricula_profesional: None }, T).unwrap();
        let u = seguridad::iniciar_sesion(&mut c, "ana", "temporal1", T).unwrap();
        assert_eq!(u.id, id);
        assert!(u.debe_cambiar_clave);
        assert_eq!(listar(&c, T).unwrap().iter().filter(|f| f.login.as_deref() == Some("ana")).count(), 1);
    }

    #[test]
    fn rechaza_login_repetido_rol_inexistente_y_clave_corta() {
        let mut c = base();
        crear_usuario(&c, 2, "admin", "ADMINISTRADOR", "clave-admin");
        let n = |login, rol, clave| NuevoUsuario { nombre: "X", login, rol, clave_temporal: clave, matricula_profesional: None };
        assert_eq!(crear(&mut c, 2, &n("ADMIN", "CAJERO", "temporal1"), T).unwrap_err().codigo(), "DUPLICADO");
        assert!(crear(&mut c, 2, &n("zzz", "FANTASMA", "temporal1"), T).is_err());
        assert_eq!(crear(&mut c, 2, &n("zzz", "CAJERO", "123"), T).unwrap_err().codigo(), "VALIDACION");
        // Un regente necesita matrícula.
        assert!(crear(&mut c, 2, &n("reg", "REGENTE", "temporal1"), T).is_err());
        crear(&mut c, 2, &NuevoUsuario { nombre: "Rita", login: "reg", rol: "REGENTE", clave_temporal: "temporal1", matricula_profesional: Some("M-77") }, T).unwrap();
    }

    #[test]
    fn nadie_se_cambia_el_rol_ni_se_desactiva_a_si_mismo() {
        let mut c = base();
        crear_usuario(&c, 2, "admin", "ADMINISTRADOR", "clave-admin");
        assert_eq!(cambiar_rol(&mut c, 2, 2, "CAJERO", None, T).unwrap_err().codigo(), "VALIDACION");
        assert_eq!(cambiar_estado(&mut c, 2, 2, false, T).unwrap_err().codigo(), "VALIDACION");
        assert_eq!(restablecer_clave(&mut c, 2, 2, "temporal1", T).unwrap_err().codigo(), "VALIDACION");
    }

    #[test]
    fn desactivar_cierra_sus_sesiones_y_le_quita_el_acceso() {
        let mut c = base();
        crear_usuario(&c, 2, "admin", "ADMINISTRADOR", "clave-admin");
        crear_usuario(&c, 3, "ana", "CAJERO", "clave-ana");
        let s = seguridad::iniciar_sesion(&mut c, "ana", "clave-ana", T).unwrap();
        cambiar_estado(&mut c, 2, 3, false, "2026-12-01 16:00:00").unwrap();
        let fin: Option<String> = c.query_row("SELECT motivo_fin FROM sesion WHERE id=?", [s.sesion_id], |f| f.get(0)).unwrap();
        assert_eq!(fin.as_deref(), Some("CAMBIO_USUARIO"));
        assert!(seguridad::iniciar_sesion(&mut c, "ana", "clave-ana", T).is_err());
        assert!(seguridad::exigir(&c, 3, "venta.vender", T).is_err());
        cambiar_estado(&mut c, 2, 3, true, T).unwrap();
        seguridad::iniciar_sesion(&mut c, "ana", "clave-ana", T).unwrap();
    }

    #[test]
    fn restablecer_desbloquea_y_obliga_a_cambiar() {
        let mut c = base();
        crear_usuario(&c, 2, "admin", "ADMINISTRADOR", "clave-admin");
        crear_usuario(&c, 3, "ana", "CAJERO", "clave-ana");
        for _ in 0..5 { let _ = seguridad::iniciar_sesion(&mut c, "ana", "mala", T); }
        assert_eq!(seguridad::iniciar_sesion(&mut c, "ana", "clave-ana", T).unwrap_err().codigo(), "USUARIO_BLOQUEADO");
        restablecer_clave(&mut c, 2, 3, "temporal9", T).unwrap();
        let u = seguridad::iniciar_sesion(&mut c, "ana", "temporal9", T).unwrap();
        assert!(u.debe_cambiar_clave);
    }

    #[test]
    fn cambiar_rol_se_audita_con_antes_y_despues() {
        let mut c = base();
        crear_usuario(&c, 2, "admin", "ADMINISTRADOR", "clave-admin");
        crear_usuario(&c, 3, "ana", "CAJERO", "clave-ana");
        cambiar_rol(&mut c, 2, 3, "SUPERVISOR", None, T).unwrap();
        let d: String = c.query_row("SELECT detalle FROM auditoria WHERE accion='USUARIO_ROL_CAMBIADO'", [], |f| f.get(0)).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&d).unwrap(), json!({"antes": "CAJERO", "despues": "SUPERVISOR"}));
        assert_eq!(cambiar_rol(&mut c, 2, 99, "CAJERO", None, T).unwrap_err().codigo(), "NO_ENCONTRADO");
    }

    #[test]
    fn lista_los_roles_con_sus_permisos() {
        let c = base();
        let roles = listar_roles(&c).unwrap();
        let cajero = roles.iter().find(|r| r.codigo == "CAJERO").unwrap();
        assert!(cajero.es_sistema && cajero.permisos.contains(&"venta.vender".to_string()));
        assert_eq!(roles.len(), 4);
    }
}
