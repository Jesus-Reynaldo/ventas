//! Datos mínimos de una instalación nueva: un usuario administrador SIN contraseña (la fija el asistente
//! de primer arranque), el mostrador, una caja y el modo `SIN_FACTURA`. Las ubicaciones y cajas reales
//! se configuran después.

use crate::error::Resultado;
use rusqlite::Connection;

/// La instalación es de una sola caja: todas las ventas van a este punto de venta.
pub const PUNTO_VENTA_PROVISIONAL: i64 = 1;
/// Ubicación donde se registran las entradas desde la pantalla de productos.
pub const UBICACION_MOSTRADOR: i64 = 1;

/// Crea usuario, mostrador, caja y modo `SIN_FACTURA` si la base está vacía. Idempotente.
pub fn sembrar_minimo(c: &mut Connection, ahora: &str) -> Resultado<()> {
    let tx = super::escritura(c)?;
    let hay: i64 = tx.query_row("SELECT (SELECT count(*) FROM usuario) + (SELECT count(*) FROM punto_venta)", [], |f| f.get(0))?;
    if hay == 0 {
        tx.execute_batch(
            "INSERT INTO usuario(id,nombre,rol) VALUES (1,'Administrador','ADMINISTRADOR');
             INSERT INTO ubicacion(id,nombre,permite_venta) VALUES (1,'Mostrador',1);
             INSERT INTO punto_venta(id,nombre) VALUES (1,'Caja 1');",
        )?;
        tx.execute(
            "INSERT INTO config_fiscal(vigente_desde,modo_facturacion,creado_por) VALUES (?, 'SIN_FACTURA', 1)",
            [ahora],
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn siembra_una_vez_y_permite_vender() {
        let mut c = crate::bd::en_memoria().unwrap();
        sembrar_minimo(&mut c, "2026-12-01 00:00:00").unwrap();
        sembrar_minimo(&mut c, "2026-12-02 00:00:00").unwrap();
        let n: i64 = c.query_row("SELECT count(*) FROM config_fiscal", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 1);
        crate::aplicacion::caja::abrir_turno(&mut c, PUNTO_VENTA_PROVISIONAL, 1, 0, "2026-12-02 12:00:00").unwrap();
    }
}
