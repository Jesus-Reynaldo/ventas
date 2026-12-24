//! Registro de auditoría (A1 a A4 de `007_usuarios_permisos.md`). Solo agrega filas.

use crate::error::Resultado;
use rusqlite::{params, Connection};
use serde_json::Value;

pub struct Evento<'a> {
    pub usuario_id: Option<i64>,
    pub accion: &'a str,
    pub denegado: bool,
    pub permiso: Option<&'a str>,
    pub entidad: Option<&'a str>,
    pub entidad_id: Option<i64>,
    pub autorizado_por: Option<i64>,
    /// Valor anterior y nuevo; nunca contraseñas, hashes ni tokens (A3).
    pub detalle: Option<Value>,
}

impl<'a> Evento<'a> {
    pub fn nuevo(usuario_id: Option<i64>, accion: &'a str) -> Self {
        Self { usuario_id, accion, denegado: false, permiso: None, entidad: None, entidad_id: None, autorizado_por: None, detalle: None }
    }
    pub fn entidad(mut self, entidad: &'a str, id: i64) -> Self {
        self.entidad = Some(entidad);
        self.entidad_id = Some(id);
        self
    }
    pub fn detalle(mut self, d: Value) -> Self {
        self.detalle = Some(d);
        self
    }
}

pub fn registrar(c: &Connection, e: &Evento, ahora: &str) -> Resultado<()> {
    c.execute(
        "INSERT INTO auditoria(fecha_hora,usuario_id,accion,resultado,permiso,entidad,entidad_id,autorizado_por,detalle)
         VALUES (?,?,?,?,?,?,?,?,?)",
        params![
            ahora,
            e.usuario_id,
            e.accion,
            if e.denegado { "DENEGADO" } else { "OK" },
            e.permiso,
            e.entidad,
            e.entidad_id,
            e.autorizado_por,
            e.detalle.as_ref().map(|d| d.to_string())
        ],
    )?;
    Ok(())
}
