//! Casos de uso. Cada uno recibe la conexión y el instante `ahora` (UTC, `YYYY-MM-DD HH:MM:SS`)
//! para poder probarse con fechas fijas, y abre una transacción `BEGIN IMMEDIATE`.
pub mod catalogo;
pub mod configuracion;
pub mod conteos;
pub mod cuentas_proveedor;
pub mod auditoria;
pub mod caja;
pub mod compras;
pub mod consulta;
pub mod devoluciones;
pub mod inicio;
pub mod laboratorios;
pub mod productos;
pub mod promociones;
pub mod puntos;
pub mod reportes;
pub mod seguridad;
pub mod stock;
pub mod ubicaciones;
pub mod usuarios;
pub mod venta;

use crate::error::{ErrorApp, Resultado};
use rusqlite::{Connection, Transaction, TransactionBehavior};

pub(crate) fn escritura(c: &mut Connection) -> Resultado<Transaction<'_>> {
    Ok(c.transaction_with_behavior(TransactionBehavior::Immediate)?)
}

pub(crate) fn requerir_texto(valor: &str, campo: &str) -> Resultado<()> {
    if valor.trim().is_empty() {
        return Err(ErrorApp::Validacion(format!("{campo} es obligatorio")));
    }
    Ok(())
}
