//! Lo que se le debe al proveedor y lo que se le devuelve (PG y DP de `006_compras_proveedores.md`).
//! El saldo de una compra es su total menos los pagos y los créditos de devoluciones confirmadas
//! (`v_compra_saldo`); la base impide pagar de más (PG1) y que un crédito deje el saldo negativo (DP4).

use super::auditoria::{self, Evento};
use super::stock::exigir_no_controlado;
use super::{escritura, requerir_texto};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaPorPagar {
    pub compra_id: i64,
    pub proveedor_id: i64,
    pub proveedor: String,
    pub documento: String,
    pub doc_fecha: String,
    pub condicion: String,
    pub pagar_hasta: Option<String>,
    pub total_centavos: i64,
    pub pagado_centavos: i64,
    pub credito_centavos: i64,
    pub saldo_centavos: i64,
    /// `PAGADA`, `POR_PAGAR`, `VENCIDA` o `CONTADO_SIN_PAGAR` (PG5), calculada con la fecha de `ahora`.
    pub situacion: String,
}

/// Compras confirmadas con su saldo. `solo_pendientes` deja las que tienen algo por pagar.
/// La situación se calcula aquí con `ahora` (la vista usa la fecha del sistema) para poder probarla.
pub fn por_pagar(c: &Connection, ahora: &str, solo_pendientes: bool) -> Resultado<Vec<FilaPorPagar>> {
    let mut st = c.prepare(
        "SELECT s.compra_id, s.proveedor_id, p.nombre, c.doc_tipo || ' ' || c.doc_numero, c.doc_fecha, s.condicion, s.pagar_hasta,
                s.total_centavos, s.pagado_centavos, s.credito_centavos, s.saldo_centavos,
                CASE WHEN s.saldo_centavos <= 0 THEN 'PAGADA'
                     WHEN s.condicion = 'CONTADO' THEN 'CONTADO_SIN_PAGAR'
                     WHEN s.pagar_hasta < date(?1, '-4 hours') THEN 'VENCIDA'
                     ELSE 'POR_PAGAR' END
         FROM v_compra_saldo s JOIN compra c ON c.id = s.compra_id JOIN proveedor p ON p.id = s.proveedor_id
         WHERE c.estado = 'CONFIRMADA' AND (?2 = 0 OR s.saldo_centavos > 0)
         ORDER BY s.saldo_centavos <= 0, coalesce(s.pagar_hasta, c.doc_fecha), c.id",
    )?;
    let filas = st
        .query_map(params![ahora, solo_pendientes as i64], |f| {
            Ok(FilaPorPagar {
                compra_id: f.get(0)?,
                proveedor_id: f.get(1)?,
                proveedor: f.get(2)?,
                documento: f.get(3)?,
                doc_fecha: f.get(4)?,
                condicion: f.get(5)?,
                pagar_hasta: f.get(6)?,
                total_centavos: f.get(7)?,
                pagado_centavos: f.get(8)?,
                credito_centavos: f.get(9)?,
                saldo_centavos: f.get(10)?,
                situacion: f.get(11)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaPago {
    pub pago_id: i64,
    pub fecha_hora: String,
    pub monto_centavos: i64,
    pub medio: String,
    pub referencia: Option<String>,
    pub usuario: String,
    pub observacion: Option<String>,
}

pub fn pagos(c: &Connection, compra_id: i64) -> Resultado<Vec<FilaPago>> {
    let mut st = c.prepare(
        "SELECT pp.id, pp.fecha_hora, pp.monto_centavos, m.nombre, pp.referencia, u.nombre, pp.observacion
         FROM pago_proveedor pp JOIN medio_pago m ON m.id = pp.medio_pago_id JOIN usuario u ON u.id = pp.usuario_id
         WHERE pp.compra_id = ? ORDER BY pp.fecha_hora, pp.id",
    )?;
    let filas = st
        .query_map([compra_id], |f| {
            Ok(FilaPago { pago_id: f.get(0)?, fecha_hora: f.get(1)?, monto_centavos: f.get(2)?, medio: f.get(3)?, referencia: f.get(4)?, usuario: f.get(5)?, observacion: f.get(6)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

pub struct NuevoPago<'a> {
    pub compra_id: i64,
    pub monto_centavos: i64,
    pub medio_pago_id: i64,
    pub referencia: Option<&'a str>,
    pub observacion: Option<&'a str>,
}

/// Registra un pago. En efectivo, el dinero sale de la caja: se anota un gasto en el turno abierto de
/// quien paga, en la misma transacción (PG2), y sin turno abierto no se puede pagar en efectivo.
pub fn registrar_pago(c: &mut Connection, p: &NuevoPago, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    if p.monto_centavos <= 0 {
        return Err(ErrorApp::Validacion("El monto debe ser mayor que cero".into()));
    }
    let referencia = p.referencia.map(str::trim).filter(|r| !r.is_empty());
    let observacion = p.observacion.map(str::trim).filter(|r| !r.is_empty());
    let tx = escritura(c)?;
    let (estado, proveedor, documento, saldo): (String, String, String, i64) = tx
        .query_row(
            "SELECT c.estado, p.nombre, c.doc_tipo || ' ' || c.doc_numero, s.saldo_centavos
             FROM compra c JOIN proveedor p ON p.id = c.proveedor_id JOIN v_compra_saldo s ON s.compra_id = c.id WHERE c.id = ?",
            [p.compra_id],
            |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Compra no encontrada".into()))?;
    if estado != "CONFIRMADA" {
        return Err(ErrorApp::Validacion("Solo se paga una compra confirmada".into()));
    }
    if p.monto_centavos > saldo {
        return Err(ErrorApp::Validacion(format!("El pago supera el saldo de la compra (Bs {}.{:02})", saldo / 100, saldo % 100)));
    }
    let (efectivo, pide_referencia, activo): (i64, i64, i64) = tx
        .query_row("SELECT es_efectivo, requiere_referencia, activo FROM medio_pago WHERE id = ?", [p.medio_pago_id], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Medio de pago no encontrado".into()))?;
    if activo == 0 {
        return Err(ErrorApp::Validacion("Ese medio de pago está inactivo".into()));
    }
    if pide_referencia != 0 && referencia.is_none() {
        return Err(ErrorApp::Validacion("Ese medio de pago necesita una referencia (número de transferencia, voucher...)".into()));
    }
    let movimiento_caja: Option<i64> = if efectivo != 0 {
        let turno: i64 = tx
            .query_row("SELECT id FROM turno_caja WHERE usuario_id = ? AND estado = 'ABIERTO'", [usuario_id], |f| f.get(0))
            .optional()?
            .ok_or_else(|| ErrorApp::Validacion("Para pagar en efectivo abra su turno de caja: el dinero sale de la caja".into()))?;
        tx.execute(
            "INSERT INTO movimiento_caja(turno_id, tipo, monto_centavos, motivo, usuario_id, fecha_hora) VALUES (?, 'GASTO', ?, ?, ?, ?)",
            params![turno, p.monto_centavos, format!("Pago a {proveedor}, {documento}"), usuario_id, ahora],
        )?;
        Some(tx.last_insert_rowid())
    } else {
        None
    };
    tx.execute(
        "INSERT INTO pago_proveedor(compra_id, monto_centavos, medio_pago_id, referencia, movimiento_caja_id, usuario_id, fecha_hora, observacion)
         VALUES (?,?,?,?,?,?,?,?)",
        params![p.compra_id, p.monto_centavos, p.medio_pago_id, referencia, movimiento_caja, usuario_id, ahora, observacion],
    )?;
    let id = tx.last_insert_rowid();
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "PAGO_PROVEEDOR").entidad("pago_proveedor", id).detalle(json!({
            "compraId": p.compra_id, "montoCentavos": p.monto_centavos, "medioPagoId": p.medio_pago_id
        })),
        ahora,
    )?;
    tx.commit()?;
    Ok(id)
}

// ---------------------------------------------------------------- Devoluciones al proveedor

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoteDevolvible {
    pub lote_id: i64,
    pub producto: String,
    pub unidad_base: String,
    pub numero: String,
    pub vencimiento: Option<String>,
    pub estado: String,
    pub ubicacion_id: i64,
    pub ubicacion: String,
    pub saldo: i64,
    /// Lo más que se puede devolver desde esta ubicación: el saldo y, si se indicó la compra, lo que
    /// falta devolver de lo recibido en ella (DP2).
    pub maximo: i64,
}

/// Lotes recibidos de ese proveedor por compras confirmadas (DP1) que todavía tienen saldo.
pub fn lotes_devolvibles(c: &Connection, proveedor_id: i64, compra_id: Option<i64>) -> Resultado<Vec<LoteDevolvible>> {
    let mut st = c.prepare(
        "SELECT l.id, p.nombre_comercial, p.unidad_base, l.numero, l.fecha_vencimiento, l.estado, u.id, u.nombre, e.cantidad,
                CASE WHEN ?2 IS NULL THEN e.cantidad ELSE min(e.cantidad,
                  (SELECT sum(cdl.cantidad_base) FROM compra_detalle_lote cdl JOIN compra_detalle d ON d.id = cdl.compra_detalle_id
                    WHERE cdl.lote_id = l.id AND d.compra_id = ?2)
                  - coalesce((SELECT sum(x.cantidad_base) FROM devolucion_proveedor_lote x JOIN devolucion_proveedor y ON y.id = x.devolucion_id
                               WHERE x.lote_id = l.id AND y.compra_id = ?2 AND y.estado <> 'CANCELADA'), 0)) END
         FROM existencia e JOIN lote l ON l.id = e.lote_id JOIN producto p ON p.id = l.producto_id JOIN ubicacion u ON u.id = e.ubicacion_id
         WHERE e.cantidad > 0 AND l.estado <> 'ANULADO'
           AND EXISTS (SELECT 1 FROM compra_detalle_lote cdl JOIN compra_detalle d ON d.id = cdl.compra_detalle_id JOIN compra c ON c.id = d.compra_id
                       WHERE cdl.lote_id = l.id AND c.proveedor_id = ?1 AND c.estado = 'CONFIRMADA' AND (?2 IS NULL OR c.id = ?2))
         ORDER BY p.nombre_comercial COLLATE NOCASE, l.fecha_vencimiento, l.numero, u.nombre",
    )?;
    let filas = st
        .query_map(params![proveedor_id, compra_id], |f| {
            Ok(LoteDevolvible {
                lote_id: f.get(0)?,
                producto: f.get(1)?,
                unidad_base: f.get(2)?,
                numero: f.get(3)?,
                vencimiento: f.get(4)?,
                estado: f.get(5)?,
                ubicacion_id: f.get(6)?,
                ubicacion: f.get(7)?,
                saldo: f.get(8)?,
                maximo: f.get(9)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas.into_iter().filter(|l| l.maximo > 0).collect())
}

pub struct LoteADevolver {
    pub lote_id: i64,
    pub ubicacion_id: i64,
    pub cantidad: i64,
}

pub struct NuevaDevolucionProveedor<'a> {
    pub proveedor_id: i64,
    /// Si se conoce, limita lo devuelto a lo recibido en ella y permite un crédito contra su saldo.
    pub compra_id: Option<i64>,
    /// `VENCIDO`, `DANADO`, `ERROR_ENTREGA`, `RETIRO_SANITARIO` u `OTRO`.
    pub motivo: &'a str,
    /// Nota de crédito, acta o guía.
    pub documento: &'a str,
    pub credito_centavos: i64,
    pub observacion: Option<&'a str>,
    pub lotes: Vec<LoteADevolver>,
    pub clave_operacion: &'a str,
}

fn texto_problema_devolucion(p: &str) -> &str {
    match p {
        "SIN_LOTES" => "la devolución no tiene lotes",
        "CREDITO_SUPERA_EL_SALDO" => "el crédito supera el saldo de la compra",
        otro => otro,
    }
}

/// Saca los lotes del stock y confirma la devolución en una sola transacción. Repetir la misma
/// `clave_operacion` devuelve la devolución ya registrada sin mover el stock otra vez.
pub fn registrar_devolucion(c: &mut Connection, d: &NuevaDevolucionProveedor, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    if !matches!(d.motivo, "VENCIDO" | "DANADO" | "ERROR_ENTREGA" | "RETIRO_SANITARIO" | "OTRO") {
        return Err(ErrorApp::Validacion("Motivo de devolución no válido".into()));
    }
    requerir_texto(d.documento, "El documento (nota de crédito, acta o guía)")?;
    requerir_texto(d.clave_operacion, "La clave de la operación")?;
    if d.lotes.is_empty() {
        return Err(ErrorApp::Validacion("Elija al menos un lote para devolver".into()));
    }
    if d.lotes.iter().any(|l| l.cantidad < 1) {
        return Err(ErrorApp::Validacion("Cada cantidad debe ser 1 o más".into()));
    }
    if d.credito_centavos < 0 {
        return Err(ErrorApp::Validacion("El crédito no puede ser negativo".into()));
    }
    if d.credito_centavos > 0 && d.compra_id.is_none() {
        return Err(ErrorApp::Validacion("Para registrar un crédito indique a qué compra se aplica".into()));
    }
    let tx = escritura(c)?;
    let previa: Option<i64> = tx
        .query_row("SELECT referencia_id FROM movimiento_stock WHERE clave_operacion = ?", [format!("{}:1", d.clave_operacion)], |f| f.get(0))
        .optional()?;
    if let Some(id) = previa {
        return Ok(id);
    }
    let activo: Option<i64> = tx.query_row("SELECT activo FROM proveedor WHERE id = ?", [d.proveedor_id], |f| f.get(0)).optional()?;
    activo.ok_or_else(|| ErrorApp::NoEncontrado("Proveedor no encontrado".into()))?;
    if let Some(compra) = d.compra_id {
        let fila: Option<(i64, String, i64)> = tx
            .query_row("SELECT c.proveedor_id, c.estado, s.saldo_centavos FROM compra c JOIN v_compra_saldo s ON s.compra_id = c.id WHERE c.id = ?", [compra], |f| {
                Ok((f.get(0)?, f.get(1)?, f.get(2)?))
            })
            .optional()?;
        let (proveedor, estado, saldo) = fila.ok_or_else(|| ErrorApp::NoEncontrado("Compra no encontrada".into()))?;
        if proveedor != d.proveedor_id || estado != "CONFIRMADA" {
            return Err(ErrorApp::Validacion("La compra no es una compra confirmada de ese proveedor".into()));
        }
        if d.credito_centavos > saldo {
            return Err(ErrorApp::Validacion(format!("El crédito supera el saldo de la compra (Bs {}.{:02})", saldo / 100, saldo % 100)));
        }
    }
    let mut vistos = vec![];
    for l in &d.lotes {
        if vistos.contains(&(l.lote_id, l.ubicacion_id)) {
            return Err(ErrorApp::Validacion("Un lote aparece dos veces en la misma ubicación".into()));
        }
        vistos.push((l.lote_id, l.ubicacion_id));
        let producto: i64 = tx
            .query_row("SELECT producto_id FROM lote WHERE id = ?", [l.lote_id], |f| f.get(0))
            .optional()?
            .ok_or_else(|| ErrorApp::NoEncontrado("Lote no encontrado".into()))?;
        exigir_no_controlado(&tx, producto)?;
        let saldo: i64 = tx
            .query_row("SELECT cantidad FROM existencia WHERE lote_id = ? AND ubicacion_id = ?", params![l.lote_id, l.ubicacion_id], |f| f.get(0))
            .optional()?
            .unwrap_or(0);
        if l.cantidad > saldo {
            let numero: String = tx.query_row("SELECT numero FROM lote WHERE id = ?", [l.lote_id], |f| f.get(0))?;
            return Err(ErrorApp::Validacion(format!("Del lote {numero} solo hay {saldo} en esa ubicación")));
        }
    }
    tx.execute(
        "INSERT INTO devolucion_proveedor(proveedor_id, compra_id, motivo, documento, credito_centavos, usuario_id, creado_en, observacion)
         VALUES (?,?,?,?,?,?,?,?)",
        params![d.proveedor_id, d.compra_id, d.motivo, d.documento.trim(), d.credito_centavos, usuario_id, ahora, d.observacion.map(str::trim).filter(|o| !o.is_empty())],
    )?;
    let id = tx.last_insert_rowid();
    for (i, l) in d.lotes.iter().enumerate() {
        tx.execute(
            "INSERT INTO movimiento_stock(lote_id, ubicacion_id, tipo, cantidad, motivo, referencia_tipo, referencia_id, clave_operacion, usuario_id, fecha_hora)
             VALUES (?,?,'DEVOLUCION_PROVEEDOR',?,?,'DEVOLUCION_PROVEEDOR',?,?,?,?)",
            params![l.lote_id, l.ubicacion_id, -l.cantidad, d.documento.trim(), id, format!("{}:{}", d.clave_operacion, i + 1), usuario_id, ahora],
        )?;
        let mov = tx.last_insert_rowid();
        // Los triggers de 006 comprueban que el lote vino de ese proveedor y no se devuelve de más (DP1, DP2).
        tx.execute(
            "INSERT INTO devolucion_proveedor_lote(devolucion_id, lote_id, ubicacion_id, cantidad_base, movimiento_stock_id) VALUES (?,?,?,?,?)",
            params![id, l.lote_id, l.ubicacion_id, l.cantidad, mov],
        )?;
    }
    tx.execute("UPDATE devolucion_proveedor SET estado = 'CONFIRMADA', confirmado_en = ? WHERE id = ?", params![ahora, id])?;
    let mut st = tx.prepare("SELECT problema FROM v_devprov_descuadre WHERE devolucion_id = ?")?;
    let problemas = st.query_map([id], |f| f.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    drop(st);
    if !problemas.is_empty() {
        let legible: Vec<&str> = problemas.iter().map(|p| texto_problema_devolucion(p)).collect();
        return Err(ErrorApp::Validacion(format!("La devolución no pasó la verificación: {}", legible.join("; "))));
    }
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "DEVOLUCION_PROVEEDOR").entidad("devolucion_proveedor", id).detalle(json!({
            "proveedorId": d.proveedor_id, "compraId": d.compra_id, "motivo": d.motivo, "creditoCentavos": d.credito_centavos,
            "unidades": d.lotes.iter().map(|l| l.cantidad).sum::<i64>()
        })),
        ahora,
    )?;
    tx.commit()?;
    Ok(id)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaDevolucionProveedor {
    pub devolucion_id: i64,
    pub fecha_hora: String,
    pub proveedor: String,
    pub compra: Option<String>,
    pub motivo: String,
    pub documento: String,
    pub credito_centavos: i64,
    pub unidades: i64,
    pub usuario: String,
}

pub fn listar_devoluciones(c: &Connection, proveedor_id: Option<i64>) -> Resultado<Vec<FilaDevolucionProveedor>> {
    let mut st = c.prepare(
        "SELECT dp.id, coalesce(dp.confirmado_en, dp.creado_en), p.nombre, c.doc_tipo || ' ' || c.doc_numero, dp.motivo, dp.documento, dp.credito_centavos,
                coalesce((SELECT sum(cantidad_base) FROM devolucion_proveedor_lote WHERE devolucion_id = dp.id), 0), u.nombre
         FROM devolucion_proveedor dp JOIN proveedor p ON p.id = dp.proveedor_id JOIN usuario u ON u.id = dp.usuario_id
         LEFT JOIN compra c ON c.id = dp.compra_id
         WHERE dp.estado = 'CONFIRMADA' AND (?1 IS NULL OR dp.proveedor_id = ?1)
         ORDER BY dp.id DESC LIMIT 200",
    )?;
    let filas = st
        .query_map([proveedor_id], |f| {
            Ok(FilaDevolucionProveedor {
                devolucion_id: f.get(0)?,
                fecha_hora: f.get(1)?,
                proveedor: f.get(2)?,
                compra: f.get(3)?,
                motivo: f.get(4)?,
                documento: f.get(5)?,
                credito_centavos: f.get(6)?,
                unidades: f.get(7)?,
                usuario: f.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::catalogo::{alta_producto, AltaProducto, NuevoProducto};
    use crate::aplicacion::compras::{self, Cabecera, LineaNueva, LoteRecibido, Recepcion};
    use crate::aplicacion::{caja, inicio};

    const T1: &str = "2026-12-02 12:00:00";
    const DESPUES: &str = "2027-01-20 12:00:00";

    struct Mundo {
        c: Connection,
        prov: i64,
        compra: i64,
        lote: i64,
    }

    /// Una compra a crédito de 20 unidades por Bs 40,00, recibida en el mostrador (lote L1), con pago hasta el 2027-01-15.
    fn mundo() -> Mundo {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        let prov = compras::crear_proveedor(&mut c, &compras::DatosProveedor { nombre: "Droguería", nit: None, telefono: None, email: None }, 1, T1).unwrap();
        let p = alta_producto(
            &mut c,
            &AltaProducto {
                producto: NuevoProducto { codigo_interno: "A", nombre_comercial: "Aspirina", tipo: "OTRO", categoria: "LIBRE", es_antimicrobiano: false, unidad_base: "u", precio_base_centavos: 300 },
                codigo_barras: None,
                entrada: None,
            },
            1,
            T1,
        )
        .unwrap();
        let cab = Cabecera {
            proveedor_id: prov, doc_tipo: "NOTA_ENTREGA", doc_numero: "N-1", doc_autorizacion: None, doc_fecha: "2026-12-01", total_documento_centavos: 4000,
            descuento_global_centavos: 0, condicion: "CREDITO", pagar_hasta: Some("2027-01-15"), observacion: None,
        };
        let linea = LineaNueva { presentacion_id: p.presentacion_base_id, cantidad: 20, bonificacion: 0, costo_bruto_centavos: 4000, descuento_centavos: 0, temperatura_dc: None };
        let compra = compras::guardar_borrador(&mut c, None, &cab, &[linea], 1, T1).unwrap();
        let rec = Recepcion { linea: 1, ubicacion_id: 1, lotes: vec![LoteRecibido { numero: "L1", vencimiento: Some("2027-12-31"), cantidad_base: 20 }] };
        compras::confirmar(&mut c, compra, &[rec], None, 1, T1).unwrap();
        let lote = c.query_row("SELECT id FROM lote WHERE producto_id = ?", [p.producto_id], |f| f.get(0)).unwrap();
        Mundo { c, prov, compra, lote }
    }

    fn medio(c: &Connection, codigo: &str) -> i64 {
        c.query_row("SELECT id FROM medio_pago WHERE codigo = ?", [codigo], |f| f.get(0)).unwrap()
    }

    fn pago(compra_id: i64, monto: i64, medio_pago_id: i64, referencia: Option<&str>) -> NuevoPago<'_> {
        NuevoPago { compra_id, monto_centavos: monto, medio_pago_id, referencia, observacion: None }
    }

    fn devolucion(prov: i64, lote: i64, compra: Option<i64>, cantidad: i64, credito: i64, clave: &'static str) -> NuevaDevolucionProveedor<'static> {
        NuevaDevolucionProveedor {
            proveedor_id: prov, compra_id: compra, motivo: "DANADO", documento: "NC-1", credito_centavos: credito, observacion: None,
            lotes: vec![LoteADevolver { lote_id: lote, ubicacion_id: 1, cantidad }], clave_operacion: clave,
        }
    }

    fn situacion(m: &Mundo, ahora: &str) -> (i64, String) {
        let f = por_pagar(&m.c, ahora, false).unwrap().into_iter().find(|f| f.compra_id == m.compra).unwrap();
        (f.saldo_centavos, f.situacion)
    }

    #[test]
    fn pagos_bajan_el_saldo_y_el_efectivo_sale_de_la_caja() {
        let mut m = mundo();
        assert_eq!(situacion(&m, T1), (4000, "POR_PAGAR".into()));
        assert_eq!(situacion(&m, DESPUES).1, "VENCIDA");
        let tr = medio(&m.c, "TRANSFERENCIA");
        assert!(registrar_pago(&mut m.c, &pago(m.compra, 1000, tr, None), 1, T1).is_err()); // falta la referencia
        registrar_pago(&mut m.c, &pago(m.compra, 1000, tr, Some("TRX-9")), 1, T1).unwrap();
        // Efectivo sin turno: no; con turno, queda como gasto de caja y baja el efectivo esperado.
        let ef = medio(&m.c, "EFECTIVO");
        assert!(registrar_pago(&mut m.c, &pago(m.compra, 500, ef, None), 1, T1).is_err());
        let turno = caja::abrir_turno(&mut m.c, 1, 1, 10_000, T1).unwrap();
        registrar_pago(&mut m.c, &pago(m.compra, 500, ef, None), 1, T1).unwrap();
        let esperado: i64 = m.c.query_row("SELECT esperado_centavos FROM v_turno_efectivo WHERE turno_id = ?", [turno], |f| f.get(0)).unwrap();
        assert_eq!(esperado, 9_500);
        assert_eq!(situacion(&m, T1), (2500, "POR_PAGAR".into()));
        assert!(registrar_pago(&mut m.c, &pago(m.compra, 2501, tr, Some("x")), 1, T1).is_err()); // más que el saldo
        registrar_pago(&mut m.c, &pago(m.compra, 2500, tr, Some("TRX-10")), 1, T1).unwrap();
        assert_eq!(situacion(&m, DESPUES), (0, "PAGADA".into()));
        assert!(por_pagar(&m.c, T1, true).unwrap().is_empty());
        assert_eq!(pagos(&m.c, m.compra).unwrap().len(), 3);
    }

    #[test]
    fn devolver_saca_stock_y_el_credito_baja_el_saldo() {
        let mut m = mundo();
        assert_eq!(lotes_devolvibles(&m.c, m.prov, Some(m.compra)).unwrap()[0].maximo, 20);
        let id = registrar_devolucion(&mut m.c, &devolucion(m.prov, m.lote, Some(m.compra), 5, 1000, "d1"), 1, T1).unwrap();
        // Reintento con la misma clave: la misma devolución, sin mover stock otra vez.
        assert_eq!(registrar_devolucion(&mut m.c, &devolucion(m.prov, m.lote, Some(m.compra), 5, 1000, "d1"), 1, T1).unwrap(), id);
        let saldo: i64 = m.c.query_row("SELECT cantidad FROM existencia WHERE lote_id = ?", [m.lote], |f| f.get(0)).unwrap();
        assert_eq!(saldo, 15);
        assert_eq!(situacion(&m, T1).0, 3000);
        assert_eq!(lotes_devolvibles(&m.c, m.prov, Some(m.compra)).unwrap()[0].maximo, 15);
        assert_eq!(listar_devoluciones(&m.c, Some(m.prov)).unwrap()[0].unidades, 5);
        // Un crédito mayor que el saldo, más unidades que el saldo, o crédito sin compra: no.
        assert!(registrar_devolucion(&mut m.c, &devolucion(m.prov, m.lote, Some(m.compra), 1, 3001, "d2"), 1, T1).is_err());
        assert!(registrar_devolucion(&mut m.c, &devolucion(m.prov, m.lote, Some(m.compra), 16, 0, "d3"), 1, T1).is_err());
        assert!(registrar_devolucion(&mut m.c, &devolucion(m.prov, m.lote, None, 1, 100, "d4"), 1, T1).is_err());
        let saldo: i64 = m.c.query_row("SELECT cantidad FROM existencia WHERE lote_id = ?", [m.lote], |f| f.get(0)).unwrap();
        assert_eq!(saldo, 15);
    }

    #[test]
    fn solo_se_devuelve_lo_recibido_de_ese_proveedor() {
        let mut m = mundo();
        let otro = compras::crear_proveedor(&mut m.c, &compras::DatosProveedor { nombre: "Otro", nit: None, telefono: None, email: None }, 1, T1).unwrap();
        assert!(lotes_devolvibles(&m.c, otro, None).unwrap().is_empty());
        let mut d = devolucion(m.prov, m.lote, None, 1, 0, "x");
        d.proveedor_id = otro;
        assert_eq!(registrar_devolucion(&mut m.c, &d, 1, T1).unwrap_err().codigo(), "REGLA_NEGOCIO");
        let n: i64 = m.c.query_row("SELECT count(*) FROM devolucion_proveedor", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 0);
    }
}
