//! Laboratorios y sus líneas comerciales. La línea pertenece a un laboratorio y no cambia de dueño
//! (regla de `001`); desactivar no borra: el producto conserva su laboratorio y deja de ofrecerse para nuevos.

use super::auditoria::{self, Evento};
use super::{escritura, requerir_texto};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaLinea {
    pub linea_id: i64,
    pub nombre: String,
    pub activo: bool,
    pub productos: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaLaboratorio {
    pub laboratorio_id: i64,
    pub nombre: String,
    pub activo: bool,
    pub productos: i64,
    pub lineas: Vec<FilaLinea>,
}

pub fn listar(c: &Connection, incluir_inactivos: bool) -> Resultado<Vec<FilaLaboratorio>> {
    let mut st = c.prepare(
        "SELECT l.id, l.nombre, l.activo, (SELECT count(*) FROM producto p WHERE p.laboratorio_id = l.id)
         FROM laboratorio l WHERE (?1 = 1 OR l.activo = 1) ORDER BY l.activo DESC, l.nombre COLLATE NOCASE",
    )?;
    let mut labs = st
        .query_map([incluir_inactivos as i64], |f| {
            Ok(FilaLaboratorio { laboratorio_id: f.get(0)?, nombre: f.get(1)?, activo: f.get::<_, i64>(2)? != 0, productos: f.get(3)?, lineas: vec![] })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut lin = c.prepare(
        "SELECT li.id, li.nombre, li.activo, (SELECT count(*) FROM producto p WHERE p.linea_id = li.id)
         FROM linea li WHERE li.laboratorio_id = ?1 AND (?2 = 1 OR li.activo = 1) ORDER BY li.activo DESC, li.nombre COLLATE NOCASE",
    )?;
    for l in &mut labs {
        l.lineas = lin
            .query_map(params![l.laboratorio_id, incluir_inactivos as i64], |f| {
                Ok(FilaLinea { linea_id: f.get(0)?, nombre: f.get(1)?, activo: f.get::<_, i64>(2)? != 0, productos: f.get(3)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
    }
    Ok(labs)
}

/// `NOCASE` de SQLite solo iguala mayúsculas ASCII ("BAGÓ" y "Bagó" serían distintos); aquí se compara en Rust.
/// `sql` devuelve los nombres con los que no se puede repetir.
fn nombre_libre(c: &Connection, sql: &str, p: impl rusqlite::Params, nombre: &str, mensaje: &str) -> Resultado<()> {
    let buscado = nombre.trim().to_lowercase();
    let mut st = c.prepare(sql)?;
    let nombres = st.query_map(p, |f| f.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    if nombres.iter().any(|n| n.to_lowercase() == buscado) {
        return Err(ErrorApp::Validacion(mensaje.into()));
    }
    Ok(())
}

pub fn crear_laboratorio(c: &mut Connection, nombre: &str, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    requerir_texto(nombre, "El nombre del laboratorio")?;
    let tx = escritura(c)?;
    nombre_libre(&tx, "SELECT nombre FROM laboratorio", [], nombre, "Ya existe un laboratorio con ese nombre")?;
    tx.execute("INSERT INTO laboratorio(nombre) VALUES (?)", [nombre.trim()])?;
    let id = tx.last_insert_rowid();
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "LABORATORIO_CREADO").entidad("laboratorio", id).detalle(json!({ "nombre": nombre.trim() })), ahora)?;
    tx.commit()?;
    Ok(id)
}

pub fn renombrar_laboratorio(c: &mut Connection, laboratorio_id: i64, nombre: &str, usuario_id: i64, ahora: &str) -> Resultado<()> {
    requerir_texto(nombre, "El nombre del laboratorio")?;
    let tx = escritura(c)?;
    let antes: String = tx
        .query_row("SELECT nombre FROM laboratorio WHERE id = ?", [laboratorio_id], |f| f.get(0))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Laboratorio no encontrado".into()))?;
    if antes == nombre.trim() {
        return Ok(());
    }
    nombre_libre(&tx, "SELECT nombre FROM laboratorio WHERE id <> ?", [laboratorio_id], nombre, "Ya existe un laboratorio con ese nombre")?;
    tx.execute("UPDATE laboratorio SET nombre = ? WHERE id = ?", params![nombre.trim(), laboratorio_id])?;
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "LABORATORIO_EDITADO").entidad("laboratorio", laboratorio_id).detalle(json!({ "nombre": { "antes": antes, "despues": nombre.trim() } })),
        ahora,
    )?;
    tx.commit()?;
    Ok(())
}

pub fn cambiar_activo_laboratorio(c: &mut Connection, laboratorio_id: i64, activo: bool, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    let n = tx.execute("UPDATE laboratorio SET activo = ?1 WHERE id = ?2 AND activo <> ?1", params![activo as i64, laboratorio_id])?;
    if n == 0 {
        let existe: Option<i64> = tx.query_row("SELECT id FROM laboratorio WHERE id = ?", [laboratorio_id], |f| f.get(0)).optional()?;
        existe.ok_or_else(|| ErrorApp::NoEncontrado("Laboratorio no encontrado".into()))?;
        return Ok(());
    }
    let accion = if activo { "LABORATORIO_ACTIVADO" } else { "LABORATORIO_DESACTIVADO" };
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), accion).entidad("laboratorio", laboratorio_id), ahora)?;
    tx.commit()?;
    Ok(())
}

pub fn crear_linea(c: &mut Connection, laboratorio_id: i64, nombre: &str, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    requerir_texto(nombre, "El nombre de la línea")?;
    let tx = escritura(c)?;
    let activo: i64 = tx
        .query_row("SELECT activo FROM laboratorio WHERE id = ?", [laboratorio_id], |f| f.get(0))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Laboratorio no encontrado".into()))?;
    if activo == 0 {
        return Err(ErrorApp::Validacion("El laboratorio está inactivo: actívelo antes de agregarle líneas".into()));
    }
    nombre_libre(&tx, "SELECT nombre FROM linea WHERE laboratorio_id = ?", [laboratorio_id], nombre, "Ese laboratorio ya tiene una línea con ese nombre")?;
    tx.execute("INSERT INTO linea(laboratorio_id, nombre) VALUES (?, ?)", params![laboratorio_id, nombre.trim()])?;
    let id = tx.last_insert_rowid();
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "LINEA_CREADA").entidad("linea", id).detalle(json!({ "laboratorioId": laboratorio_id, "nombre": nombre.trim() })),
        ahora,
    )?;
    tx.commit()?;
    Ok(id)
}

pub fn renombrar_linea(c: &mut Connection, linea_id: i64, nombre: &str, usuario_id: i64, ahora: &str) -> Resultado<()> {
    requerir_texto(nombre, "El nombre de la línea")?;
    let tx = escritura(c)?;
    let (laboratorio_id, antes): (i64, String) = tx
        .query_row("SELECT laboratorio_id, nombre FROM linea WHERE id = ?", [linea_id], |f| Ok((f.get(0)?, f.get(1)?)))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Línea no encontrada".into()))?;
    if antes == nombre.trim() {
        return Ok(());
    }
    nombre_libre(
        &tx,
        "SELECT nombre FROM linea WHERE laboratorio_id = ?1 AND id <> ?2",
        params![laboratorio_id, linea_id],
        nombre,
        "Ese laboratorio ya tiene una línea con ese nombre",
    )?;
    tx.execute("UPDATE linea SET nombre = ? WHERE id = ?", params![nombre.trim(), linea_id])?;
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "LINEA_EDITADA").entidad("linea", linea_id).detalle(json!({ "nombre": { "antes": antes, "despues": nombre.trim() } })),
        ahora,
    )?;
    tx.commit()?;
    Ok(())
}

pub fn cambiar_activo_linea(c: &mut Connection, linea_id: i64, activo: bool, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    let n = tx.execute("UPDATE linea SET activo = ?1 WHERE id = ?2 AND activo <> ?1", params![activo as i64, linea_id])?;
    if n == 0 {
        let existe: Option<i64> = tx.query_row("SELECT id FROM linea WHERE id = ?", [linea_id], |f| f.get(0)).optional()?;
        existe.ok_or_else(|| ErrorApp::NoEncontrado("Línea no encontrada".into()))?;
        return Ok(());
    }
    let accion = if activo { "LINEA_ACTIVADA" } else { "LINEA_DESACTIVADA" };
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), accion).entidad("linea", linea_id), ahora)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::inicio;

    const T0: &str = "2026-12-01 10:00:00";

    fn base() -> Connection {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        c
    }

    #[test]
    fn crea_lista_y_renombra_con_nombres_unicos() {
        let mut c = base();
        let bago = crear_laboratorio(&mut c, " Bagó ", 1, T0).unwrap();
        let inti = crear_laboratorio(&mut c, "Inti", 1, T0).unwrap();
        assert!(crear_laboratorio(&mut c, "bagó", 1, T0).is_err()); // sin distinguir mayúsculas
        assert!(crear_laboratorio(&mut c, "  ", 1, T0).is_err());
        let ped = crear_linea(&mut c, bago, "Pediátrica", 1, T0).unwrap();
        crear_linea(&mut c, inti, "Pediátrica", 1, T0).unwrap(); // el mismo nombre en otro laboratorio sí
        assert!(crear_linea(&mut c, bago, "pediátrica", 1, T0).is_err());
        let labs = listar(&c, false).unwrap();
        assert_eq!(labs.iter().map(|l| l.nombre.as_str()).collect::<Vec<_>>(), ["Bagó", "Inti"]);
        assert_eq!(labs[0].lineas[0].linea_id, ped);
        assert!(renombrar_laboratorio(&mut c, inti, "BAGÓ", 1, T0).is_err());
        renombrar_laboratorio(&mut c, inti, "Inti S.A.", 1, T0).unwrap();
        renombrar_linea(&mut c, ped, "Pediatría", 1, T0).unwrap();
        assert_eq!(listar(&c, false).unwrap()[0].lineas[0].nombre, "Pediatría");
        let n: i64 = c.query_row("SELECT count(*) FROM auditoria WHERE accion LIKE 'LABORATORIO_%' OR accion LIKE 'LINEA_%'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 6);
    }

    #[test]
    fn desactivar_oculta_de_la_lista_y_bloquea_lineas_nuevas() {
        let mut c = base();
        let lab = crear_laboratorio(&mut c, "Vita", 1, T0).unwrap();
        let li = crear_linea(&mut c, lab, "Dermo", 1, T0).unwrap();
        cambiar_activo_linea(&mut c, li, false, 1, T0).unwrap();
        assert!(listar(&c, false).unwrap()[0].lineas.is_empty());
        cambiar_activo_laboratorio(&mut c, lab, false, 1, T0).unwrap();
        cambiar_activo_laboratorio(&mut c, lab, false, 1, T0).unwrap(); // sin cambios no audita
        assert!(listar(&c, false).unwrap().is_empty());
        let todos = listar(&c, true).unwrap();
        assert_eq!((todos[0].activo, todos[0].lineas[0].activo), (false, false));
        assert!(crear_linea(&mut c, lab, "Otra", 1, T0).is_err());
        assert_eq!(cambiar_activo_laboratorio(&mut c, 99, true, 1, T0).unwrap_err().codigo(), "NO_ENCONTRADO");
        let n: i64 = c.query_row("SELECT count(*) FROM auditoria WHERE accion = 'LABORATORIO_DESACTIVADO'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 1);
    }
}
