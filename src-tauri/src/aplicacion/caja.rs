//! Apertura de turno. El cierre con arqueo (K3 y K4) llega con la Fase 4.

use super::escritura;
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection};

/// K1: un punto de venta y un usuario tienen como máximo un turno abierto (lo exige un índice único).
pub fn abrir_turno(c: &mut Connection, punto_venta_id: i64, usuario_id: i64, apertura_centavos: i64, ahora: &str) -> Resultado<i64> {
    if apertura_centavos < 0 {
        return Err(ErrorApp::Validacion("El efectivo de apertura no puede ser negativo".into()));
    }
    let tx = escritura(c)?;
    tx.execute(
        "INSERT INTO turno_caja(punto_venta_id,usuario_id,abierto_en,apertura_centavos) VALUES (?,?,?,?)",
        params![punto_venta_id, usuario_id, ahora, apertura_centavos],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}
