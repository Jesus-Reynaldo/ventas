//! Devoluciones y anulaciones de ventas (módulo 003).
//!
//! Una devolución regresa al stock lo vendido, lote por lote, a una ubicación sin venta (`Devoluciones`)
//! donde espera su revisión, y reembolsa el neto de lo devuelto por un medio de pago. Una anulación es una
//! devolución de todas las líneas que además pasa la venta a `ANULADA`. Todo ocurre en una transacción y
//! termina consultando `v_venta_descuadre`.
//!
//! Fuera de este corte: ventas con puntos, canje o descuento adicional (llegan con promociones y puntos),
//! productos con libro de control (Fase 4, recetas), y autorización de un supervisor para el cajero.

use super::auditoria::{self, Evento};
use super::puntos;
use super::{escritura, requerir_texto};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;

pub const UBICACION_DEVOLUCIONES: &str = "Devoluciones";

pub struct LineaDevuelta {
    pub venta_detalle_id: i64,
    /// En la presentación vendida.
    pub cantidad: i64,
}

pub struct DevolucionNueva<'a> {
    pub clave_operacion: &'a str,
    pub venta_id: i64,
    /// `DEVOLUCION` (parcial o total) o `ANULACION` (toda la venta, pasa a `ANULADA`).
    pub tipo: &'a str,
    pub motivo: &'a str,
    /// Ignorado en una anulación: siempre cubre todas las líneas.
    pub lineas: Vec<LineaDevuelta>,
    pub medio_pago_id: Option<i64>,
    pub referencia: Option<&'a str>,
    pub autorizado_por: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevolucionRegistrada {
    pub devolucion_id: i64,
    pub reembolso_centavos: i64,
    pub repetida: bool,
}

struct Linea {
    id: i64,
    numero: i64,
    descripcion: String,
    factor: i64,
    cantidad: i64,
    neto: i64,
    devuelta: i64,
    elegible: bool,
    canje: i64,
}

/// Neto acumulado que corresponde a haber devuelto `q` de `total` unidades de una línea: proporcional y,
/// al completar la línea, exacto (lo que faltaba por reembolsar). Así la suma de varias devoluciones
/// nunca difiere del neto de la venta, sin guardar nada más.
fn neto_acumulado(neto: i64, total: i64, q: i64) -> i64 {
    if q >= total { neto } else { neto * q / total }
}

pub fn registrar(c: &mut Connection, d: &DevolucionNueva, usuario_id: i64, ahora: &str) -> Resultado<DevolucionRegistrada> {
    if d.clave_operacion.trim().is_empty() {
        return Err(ErrorApp::Validacion("Falta la clave de la operación".into()));
    }
    if !matches!(d.tipo, "DEVOLUCION" | "ANULACION") {
        return Err(ErrorApp::Validacion("Tipo de operación no válido".into()));
    }
    requerir_texto(d.motivo, "El motivo")?;
    let tx = escritura(c)?;

    // Reintento: la misma clave devuelve lo ya registrado.
    let previa: Option<(i64, i64)> =
        tx.query_row("SELECT id, reembolso_centavos FROM devolucion WHERE clave_operacion = ?", [d.clave_operacion], |f| Ok((f.get(0)?, f.get(1)?))).optional()?;
    if let Some((devolucion_id, reembolso_centavos)) = previa {
        return Ok(DevolucionRegistrada { devolucion_id, reembolso_centavos, repetida: true });
    }

    let (estado, adicional, programa): (String, i64, Option<i64>) = tx
        .query_row("SELECT estado, descuento_adicional_centavos, programa_id FROM venta WHERE id = ?", [d.venta_id], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Venta no encontrada".into()))?;
    if estado == "ANULADA" {
        return Err(ErrorApp::Validacion("La venta ya está anulada".into()));
    }
    // El descuento adicional solo viene del canje de puntos, que exige programa.
    if adicional > 0 && programa.is_none() {
        return Err(ErrorApp::NoSoportado("La venta tiene un descuento adicional que no es un canje de puntos".into()));
    }
    let turno: i64 = tx
        .query_row("SELECT id FROM turno_caja WHERE usuario_id = ? AND estado = 'ABIERTO'", [usuario_id], |f| f.get(0))
        .optional()?
        .ok_or_else(|| ErrorApp::Validacion("Abra su turno de caja para registrar la devolución".into()))?;

    let mut st = tx.prepare(
        "SELECT d.id, d.linea, d.descripcion, d.factor, d.cantidad, d.neto_centavos, d.canje_asignado_centavos, cc.libro,
                coalesce((SELECT sum(dd.cantidad) FROM devolucion_detalle dd WHERE dd.venta_detalle_id = d.id), 0), d.elegible_puntos
         FROM venta_detalle d JOIN categoria_control cc ON cc.id = d.categoria_control_id
         WHERE d.venta_id = ? ORDER BY d.linea",
    )?;
    let lineas = st
        .query_map([d.venta_id], |f| {
            Ok((
                Linea {
                    id: f.get(0)?, numero: f.get(1)?, descripcion: f.get(2)?, factor: f.get(3)?, cantidad: f.get(4)?, neto: f.get(5)?, devuelta: f.get(8)?,
                    elegible: f.get::<_, i64>(9)? != 0, canje: f.get(6)?,
                },
                f.get::<_, Option<String>>(7)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(st);
    for (l, libro) in &lineas {
        if libro.is_some() {
            return Err(ErrorApp::NoSoportado(format!("{}: devolver productos con libro de control necesita sus asientos (Fase 4, recetas)", l.descripcion)));
        }
    }
    let lineas: Vec<Linea> = lineas.into_iter().map(|(l, _)| l).collect();

    // Qué se devuelve: en una anulación, todo; en una devolución, lo pedido sin pasarse de lo vendido.
    let mut elegidas: Vec<(&Linea, i64)> = vec![];
    if d.tipo == "ANULACION" {
        if lineas.iter().any(|l| l.devuelta > 0) {
            return Err(ErrorApp::Validacion("La venta ya tiene devoluciones: no se puede anular completa; devuelva lo que falta".into()));
        }
        elegidas.extend(lineas.iter().map(|l| (l, l.cantidad)));
    } else {
        if d.lineas.is_empty() {
            return Err(ErrorApp::Validacion("Indique qué se devuelve".into()));
        }
        for p in &d.lineas {
            let l = lineas.iter().find(|l| l.id == p.venta_detalle_id).ok_or_else(|| ErrorApp::Validacion("Una línea no pertenece a esa venta".into()))?;
            if elegidas.iter().any(|(e, _)| e.id == l.id) {
                return Err(ErrorApp::Validacion(format!("{} está repetido", l.descripcion)));
            }
            if p.cantidad < 1 {
                return Err(ErrorApp::Validacion(format!("{}: la cantidad debe ser 1 o más", l.descripcion)));
            }
            let quedan = l.cantidad - l.devuelta;
            if p.cantidad > quedan {
                return Err(ErrorApp::Validacion(format!("{}: solo se puede devolver {quedan} (se vendieron {} y ya se devolvieron {})", l.descripcion, l.cantidad, l.devuelta)));
            }
            elegidas.push((l, p.cantidad));
        }
    }

    let neto_devuelto: i64 = elegidas.iter().map(|(l, q)| neto_acumulado(l.neto, l.cantidad, l.devuelta + q) - neto_acumulado(l.neto, l.cantidad, l.devuelta)).sum();
    let pts = match programa {
        Some(p) => Some(puntos_de_devolucion(&tx, d.venta_id, p, &lineas, &elegidas)?),
        None => None,
    };
    let (restituir, revertir, valor_restituido) = pts.as_ref().map(|p| (p.restituir, p.revertir, p.valor_restituido)).unwrap_or((0, 0, 0));
    // Lo restituido en puntos no se devuelve en dinero (002, "Devoluciones y anulaciones").
    let reembolso = neto_devuelto - valor_restituido;
    if reembolso < 0 {
        return Err(ErrorApp::Validacion("El valor de los puntos restituidos supera lo devuelto".into()));
    }
    let medio = if reembolso > 0 {
        let id = d.medio_pago_id.ok_or_else(|| ErrorApp::Validacion("Indique por qué medio se reembolsa".into()))?;
        let (activo, requiere_ref): (i64, i64) = tx
            .query_row("SELECT activo, requiere_referencia FROM medio_pago WHERE id = ?", [id], |f| Ok((f.get(0)?, f.get(1)?)))
            .optional()?
            .ok_or_else(|| ErrorApp::NoEncontrado("Medio de pago no encontrado".into()))?;
        if activo == 0 {
            return Err(ErrorApp::Validacion("El medio de pago está inactivo".into()));
        }
        if requiere_ref != 0 && d.referencia.map(str::trim).unwrap_or("").is_empty() {
            return Err(ErrorApp::Validacion("Ese medio de pago necesita su referencia".into()));
        }
        Some(id)
    } else {
        None
    };

    // Lo devuelto espera su revisión en una ubicación sin venta.
    let ubicacion: i64 = match tx.query_row("SELECT id, permite_venta FROM ubicacion WHERE nombre = ?", [UBICACION_DEVOLUCIONES], |f| Ok((f.get::<_, i64>(0)?, f.get::<_, i64>(1)?))).optional()? {
        Some((_, 1)) => return Err(ErrorApp::Validacion("La ubicación Devoluciones permite venta: corríjalo antes de devolver".into())),
        Some((id, _)) => id,
        None => {
            tx.execute("INSERT INTO ubicacion(nombre, permite_venta) VALUES (?, 0)", [UBICACION_DEVOLUCIONES])?;
            tx.last_insert_rowid()
        }
    };

    tx.execute(
        "INSERT INTO devolucion(venta_id, tipo, turno_id, usuario_id, autorizado_por, fecha_hora, motivo, neto_devuelto_centavos,
                                puntos_restituidos, puntos_revertidos, reembolso_centavos, medio_pago_id, referencia, clave_operacion)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        params![d.venta_id, d.tipo, turno, usuario_id, d.autorizado_por, ahora, d.motivo.trim(), neto_devuelto, restituir, revertir, reembolso, medio,
                d.referencia.map(str::trim).filter(|r| !r.is_empty()), d.clave_operacion],
    )?;
    let devolucion_id = tx.last_insert_rowid();

    // Primero se restituye el canje y después se revierte lo ganado: así no se crea una deuda que no corresponde.
    if let Some(p) = &pts {
        puntos::procesar_vencimientos(&tx, p.cuenta_id, usuario_id, ahora)?;
        if restituir > 0 {
            let canje = p.canje_id.expect("hay puntos que restituir solo si hubo canje");
            puntos::restituir_canje(&tx, canje, restituir, d.venta_id, d.clave_operacion, usuario_id, ahora)?;
        }
        if revertir > 0 {
            if !p.permite_saldo_negativo && revertir > puntos::disponible(&tx, p.cuenta_id, ahora)? {
                return Err(ErrorApp::Validacion("El cliente ya usó los puntos que ganó con esta venta y el programa no permite saldo negativo".into()));
            }
            let m = puntos::Movimiento {
                cuenta_id: p.cuenta_id, tipo: "REVERSO_ACUMULACION", puntos: revertir, programa_id: p.programa_id, venta_id: Some(d.venta_id),
                origen_id: p.acumulacion_id, motivo: None, clave_operacion: format!("{}:reverso", d.clave_operacion), usuario_id,
            };
            puntos::debitar(&tx, &m, p.acumulacion_id, ahora)?;
        }
    }

    for (l, q) in &elegidas {
        let base = q * l.factor;
        tx.execute("INSERT INTO devolucion_detalle(devolucion_id, venta_detalle_id, cantidad, cantidad_base) VALUES (?,?,?,?)", params![devolucion_id, l.id, q, base])?;
        let detalle_id = tx.last_insert_rowid();
        // Se regresa primero a los últimos lotes vendidos, sin pasar de lo que cada tramo sacó.
        let tramos: Vec<(i64, i64, i64)> = tx
            .prepare(
                "SELECT t.id, t.lote_id, t.cantidad_base - coalesce((SELECT sum(x.cantidad_base) FROM devolucion_detalle_lote x WHERE x.venta_detalle_lote_id = t.id), 0)
                 FROM venta_detalle_lote t WHERE t.venta_detalle_id = ? ORDER BY t.id DESC",
            )?
            .query_map([l.id], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut falta = base;
        for (n, (tramo_id, lote_id, disponible)) in tramos.into_iter().filter(|t| t.2 > 0).enumerate() {
            if falta == 0 {
                break;
            }
            let toma = falta.min(disponible);
            tx.execute(
                "INSERT INTO movimiento_stock(lote_id, ubicacion_id, tipo, cantidad, referencia_tipo, referencia_id, clave_operacion, usuario_id, fecha_hora)
                 VALUES (?,?,'DEVOLUCION_CLIENTE',?,'DEVOLUCION_DETALLE',?,?,?,?)",
                params![lote_id, ubicacion, toma, detalle_id, format!("{}:L{}:T{}", d.clave_operacion, l.numero, n + 1), usuario_id, ahora],
            )?;
            let mov = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO devolucion_detalle_lote(devolucion_detalle_id, venta_detalle_lote_id, ubicacion_id, cantidad_base, movimiento_stock_id) VALUES (?,?,?,?,?)",
                params![detalle_id, tramo_id, ubicacion, toma, mov],
            )?;
            falta -= toma;
        }
        if falta > 0 {
            return Err(ErrorApp::Validacion(format!("{}: los lotes vendidos no alcanzan para esa devolución", l.descripcion)));
        }
    }
    if d.tipo == "ANULACION" {
        tx.execute("UPDATE venta SET estado = 'ANULADA' WHERE id = ?", [d.venta_id])?;
    }

    let mut st = tx.prepare("SELECT problema FROM v_venta_descuadre WHERE venta_id = ?")?;
    let problemas = st.query_map([d.venta_id], |f| f.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    drop(st);
    if !problemas.is_empty() {
        return Err(ErrorApp::Descuadre(problemas));
    }
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), if d.tipo == "ANULACION" { "VENTA_ANULADA" } else { "DEVOLUCION_REGISTRADA" })
            .entidad("venta", d.venta_id)
            .detalle(json!({ "devolucionId": devolucion_id, "reembolsoCentavos": reembolso, "motivo": d.motivo.trim(), "puntosRestituidos": restituir, "puntosRevertidos": revertir })),
        ahora,
    )?;
    tx.commit()?;
    Ok(DevolucionRegistrada { devolucion_id, reembolso_centavos: reembolso, repetida: false })
}

struct PuntosDevolucion {
    cuenta_id: i64,
    programa_id: i64,
    permite_saldo_negativo: bool,
    canje_id: Option<i64>,
    acumulacion_id: Option<i64>,
    restituir: i64,
    revertir: i64,
    valor_restituido: i64,
}

/// Puntos de esta devolución con acumulados, para que varias devoluciones parciales no arrastren redondeos:
/// la restitución del canje es proporcional al neto elegible devuelto (todo, si se devuelve todo), y se
/// revierte lo ganado que ya no se conserva con la base elegible que queda.
fn puntos_de_devolucion(tx: &Connection, venta_id: i64, programa_id: i64, lineas: &[Linea], elegidas: &[(&Linea, i64)]) -> Resultado<PuntosDevolucion> {
    let (cuenta_id, programa_acum, puntos_originales): (i64, i64, i64) = tx.query_row(
        "SELECT cuenta_id, programa_id, puntos FROM acumulacion_venta WHERE venta_id = ?",
        [venta_id],
        |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)),
    )?;
    let prog_venta = puntos::programa(tx, programa_id)?;
    let prog_acum = puntos::programa(tx, programa_acum)?;
    let canje: Option<(i64, i64)> = tx
        .query_row(
            "SELECT m.id, -m.puntos FROM descuento_aplicado a JOIN movimiento_puntos m ON m.id = a.movimiento_puntos_id WHERE a.venta_id = ? AND a.origen = 'PUNTOS'",
            [venta_id],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .optional()?;
    let acumulacion_id: Option<i64> = tx
        .query_row("SELECT id FROM movimiento_puntos WHERE venta_id = ? AND tipo = 'ACUMULACION'", [venta_id], |f| f.get(0))
        .optional()?;
    let (ya_restituidos, ya_revertidos): (i64, i64) = tx.query_row(
        "SELECT coalesce(sum(puntos_restituidos), 0), coalesce(sum(puntos_revertidos), 0) FROM devolucion WHERE venta_id = ?",
        [venta_id],
        |f| Ok((f.get(0)?, f.get(1)?)),
    )?;
    // Devuelto de cada línea al terminar esta devolución.
    let despues = |l: &Linea| l.devuelta + elegidas.iter().find(|(e, _)| e.id == l.id).map(|(_, q)| *q).unwrap_or(0);
    let canjeados = canje.map(|c| c.1).unwrap_or(0);
    let todo_devuelto = lineas.iter().all(|l| despues(l) >= l.cantidad);
    let con_canje: Vec<&Linea> = lineas.iter().filter(|l| l.canje > 0 || l.elegible).collect();
    let neto_original: i64 = con_canje.iter().map(|l| l.neto).sum();
    let neto_devuelto: i64 = con_canje.iter().map(|l| neto_acumulado(l.neto, l.cantidad, despues(l))).sum();
    let restituidos_total = if todo_devuelto { canjeados } else if neto_original == 0 { 0 } else { canjeados * neto_devuelto / neto_original };
    let restituir = (restituidos_total - ya_restituidos).max(0);
    let base_restante: i64 = lineas
        .iter()
        .filter(|l| l.elegible)
        .map(|l| (l.neto - l.canje) - neto_acumulado(l.neto - l.canje, l.cantidad, despues(l)))
        .sum();
    let conservan = base_restante / prog_acum.centavos_por_punto;
    let revertir = (puntos_originales - ya_revertidos - conservan).max(0);
    Ok(PuntosDevolucion {
        cuenta_id,
        programa_id,
        permite_saldo_negativo: prog_venta.permite_saldo_negativo,
        canje_id: canje.map(|c| c.0),
        acumulacion_id,
        restituir,
        revertir,
        valor_restituido: restituir * prog_venta.valor_punto_centavos,
    })
}

// ---------------------------------------------------------------- Consulta

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaVenta {
    pub venta_id: i64,
    pub numero: i64,
    pub fecha_hora: String,
    pub usuario: String,
    pub total_centavos: i64,
    pub estado: String,
    pub devuelto_centavos: i64,
}

/// Ventas de un día local (Bolivia), las más recientes primero.
pub fn listar_ventas(c: &Connection, fecha_local: &str) -> Resultado<Vec<FilaVenta>> {
    let mut st = c.prepare(
        "SELECT v.id, v.numero, v.fecha_hora, u.nombre, v.total_centavos, v.estado,
                coalesce((SELECT sum(d.reembolso_centavos) FROM devolucion d WHERE d.venta_id = v.id), 0)
         FROM venta v JOIN usuario u ON u.id = v.usuario_id WHERE v.fecha_local = ? ORDER BY v.id DESC LIMIT 300",
    )?;
    let filas = st
        .query_map([fecha_local], |f| {
            Ok(FilaVenta { venta_id: f.get(0)?, numero: f.get(1)?, fecha_hora: f.get(2)?, usuario: f.get(3)?, total_centavos: f.get(4)?, estado: f.get(5)?, devuelto_centavos: f.get(6)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaVentaDetalle {
    pub venta_detalle_id: i64,
    pub descripcion: String,
    pub cantidad: i64,
    pub devuelta: i64,
    pub precio_unitario_centavos: i64,
    pub neto_centavos: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevolucionPrevia {
    pub tipo: String,
    pub fecha_hora: String,
    pub motivo: String,
    pub reembolso_centavos: i64,
    pub usuario: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetalleVenta {
    pub cabecera: FilaVenta,
    pub con_puntos_o_descuento: bool,
    pub lineas: Vec<LineaVentaDetalle>,
    pub devoluciones: Vec<DevolucionPrevia>,
}

pub fn detalle_venta(c: &Connection, venta_id: i64) -> Resultado<DetalleVenta> {
    let (cabecera, especial) = c
        .query_row(
            "SELECT v.id, v.numero, v.fecha_hora, u.nombre, v.total_centavos, v.estado,
                    coalesce((SELECT sum(d.reembolso_centavos) FROM devolucion d WHERE d.venta_id = v.id), 0),
                    v.descuento_adicional_centavos > 0 OR v.programa_id IS NOT NULL
             FROM venta v JOIN usuario u ON u.id = v.usuario_id WHERE v.id = ?",
            [venta_id],
            |f| {
                Ok((
                    FilaVenta { venta_id: f.get(0)?, numero: f.get(1)?, fecha_hora: f.get(2)?, usuario: f.get(3)?, total_centavos: f.get(4)?, estado: f.get(5)?, devuelto_centavos: f.get(6)? },
                    f.get::<_, i64>(7)? != 0,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Venta no encontrada".into()))?;
    let lineas = c
        .prepare(
            "SELECT d.id, d.descripcion, d.cantidad, coalesce((SELECT sum(x.cantidad) FROM devolucion_detalle x WHERE x.venta_detalle_id = d.id), 0),
                    d.precio_unitario_centavos, d.neto_centavos
             FROM venta_detalle d WHERE d.venta_id = ? ORDER BY d.linea",
        )?
        .query_map([venta_id], |f| {
            Ok(LineaVentaDetalle { venta_detalle_id: f.get(0)?, descripcion: f.get(1)?, cantidad: f.get(2)?, devuelta: f.get(3)?, precio_unitario_centavos: f.get(4)?, neto_centavos: f.get(5)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let devoluciones = c
        .prepare("SELECT d.tipo, d.fecha_hora, d.motivo, d.reembolso_centavos, u.nombre FROM devolucion d JOIN usuario u ON u.id = d.usuario_id WHERE d.venta_id = ? ORDER BY d.id")?
        .query_map([venta_id], |f| Ok(DevolucionPrevia { tipo: f.get(0)?, fecha_hora: f.get(1)?, motivo: f.get(2)?, reembolso_centavos: f.get(3)?, usuario: f.get(4)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(DetalleVenta { cabecera, con_puntos_o_descuento: especial, lineas, devoluciones })
}

// ---------------------------------------------------------------- Revisión de lo devuelto

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendienteRevision {
    pub lote_id: i64,
    pub ubicacion_id: i64,
    pub producto: String,
    pub unidad_base: String,
    pub lote: String,
    pub vencimiento: Option<String>,
    pub cantidad: i64,
    /// Por qué no se puede reingresar (vencido, no disponible, cadena de frío); `None` si se puede.
    pub impedimento: Option<String>,
}

/// Lo que espera en `Devoluciones`: se reingresa a una ubicación de venta o se da de baja.
pub fn pendientes_de_revision(c: &Connection, ahora: &str) -> Resultado<Vec<PendienteRevision>> {
    let mut st = c.prepare(
        "SELECT e.lote_id, e.ubicacion_id, p.nombre_comercial, p.unidad_base, l.numero, l.fecha_vencimiento, e.cantidad,
                CASE WHEN l.estado <> 'DISPONIBLE' THEN 'El lote está ' || lower(l.estado) || ': resuélvalo en Existencias o dé de baja'
                     WHEN l.fecha_vencimiento < date(?1, '-4 hours') THEN 'Está vencido: solo se puede dar de baja'
                     WHEN p.cadena_frio <> 0 THEN 'Es de cadena de frío: no se reingresa, se da de baja'
                END
         FROM existencia e JOIN ubicacion u ON u.id = e.ubicacion_id AND u.nombre = ?2
         JOIN lote l ON l.id = e.lote_id JOIN producto p ON p.id = l.producto_id
         WHERE e.cantidad > 0 ORDER BY p.nombre_comercial COLLATE NOCASE, l.fecha_vencimiento",
    )?;
    let filas = st
        .query_map(params![ahora, UBICACION_DEVOLUCIONES], |f| {
            Ok(PendienteRevision { lote_id: f.get(0)?, ubicacion_id: f.get(1)?, producto: f.get(2)?, unidad_base: f.get(3)?, lote: f.get(4)?, vencimiento: f.get(5)?, cantidad: f.get(6)?, impedimento: f.get(7)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

/// Pasa lo devuelto y revisado de `Devoluciones` a una ubicación de venta: un traslado, con su salida y su
/// entrada. Repetir la misma `clave_operacion` no vuelve a mover nada.
pub fn reingresar(c: &mut Connection, lote_id: i64, hacia_ubicacion_id: i64, cantidad: i64, clave_operacion: &str, usuario_id: i64, ahora: &str) -> Resultado<()> {
    if cantidad < 1 {
        return Err(ErrorApp::Validacion("La cantidad debe ser 1 o más".into()));
    }
    requerir_texto(clave_operacion, "La clave de la operación")?;
    let tx = escritura(c)?;
    let clave_salida = format!("{clave_operacion}:sale");
    let repetida: i64 = tx.query_row("SELECT count(*) FROM movimiento_stock WHERE clave_operacion = ?", [&clave_salida], |f| f.get(0))?;
    if repetida > 0 {
        return Ok(());
    }
    let desde: i64 = tx
        .query_row("SELECT id FROM ubicacion WHERE nombre = ?", [UBICACION_DEVOLUCIONES], |f| f.get(0))
        .optional()?
        .ok_or_else(|| ErrorApp::Validacion("No hay nada en Devoluciones".into()))?;
    let (estado, vencido, frio, libro): (String, i64, i64, i64) = tx
        .query_row(
            "SELECT l.estado, coalesce(l.fecha_vencimiento < date(?2, '-4 hours'), 0), p.cadena_frio, cc.requiere_libro
             FROM lote l JOIN producto p ON p.id = l.producto_id JOIN categoria_control cc ON cc.id = p.categoria_control_id WHERE l.id = ?1",
            params![lote_id, ahora],
            |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Lote no encontrado".into()))?;
    if libro != 0 {
        return Err(ErrorApp::NoSoportado("Los productos con libro de control se mueven con sus asientos (Fase 4, recetas)".into()));
    }
    if estado != "DISPONIBLE" {
        return Err(ErrorApp::Validacion(format!("El lote está {}: no se reingresa a la venta", estado.to_lowercase())));
    }
    if vencido != 0 {
        return Err(ErrorApp::Validacion("El lote está vencido: solo se puede dar de baja".into()));
    }
    if frio != 0 {
        return Err(ErrorApp::Validacion("Un producto de cadena de frío devuelto no se reingresa: dé de baja".into()));
    }
    let destino: Option<(i64, i64)> = tx.query_row("SELECT activo, permite_venta FROM ubicacion WHERE id = ?", [hacia_ubicacion_id], |f| Ok((f.get(0)?, f.get(1)?))).optional()?;
    if destino != Some((1, 1)) {
        return Err(ErrorApp::Validacion("El destino debe ser una ubicación activa que permita la venta".into()));
    }
    let saldo: i64 = tx
        .query_row("SELECT cantidad FROM existencia WHERE lote_id = ? AND ubicacion_id = ?", params![lote_id, desde], |f| f.get(0))
        .optional()?
        .unwrap_or(0);
    if cantidad > saldo {
        return Err(ErrorApp::Validacion(format!("En Devoluciones solo hay {saldo} de ese lote")));
    }
    for (ubicacion, delta, clave) in [(desde, -cantidad, clave_salida), (hacia_ubicacion_id, cantidad, format!("{clave_operacion}:entra"))] {
        tx.execute(
            "INSERT INTO movimiento_stock(lote_id, ubicacion_id, tipo, cantidad, motivo, referencia_tipo, clave_operacion, usuario_id, fecha_hora)
             VALUES (?,?,'TRASLADO',?,'Reingreso tras revisar una devolución','REVISION_DEVOLUCION',?,?,?)",
            params![lote_id, ubicacion, delta, clave, usuario_id, ahora],
        )?;
    }
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "DEVOLUCION_REINGRESADA").entidad("lote", lote_id).detalle(json!({ "cantidad": cantidad, "haciaUbicacionId": hacia_ubicacion_id })),
        ahora,
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    #![allow(unused_variables)]
    use super::*;
    use crate::aplicacion::venta::{confirmar_venta, LineaVenta, NuevaVenta, PagoVenta};
    use crate::aplicacion::{caja, catalogo};

    const T0: &str = "2026-12-01 15:00:00";
    const T1: &str = "2026-12-01 16:00:00";
    const T2: &str = "2026-12-01 17:00:00";

    struct Mundo {
        c: Connection,
        producto: i64,
        base: i64,
        caja_x10: i64,
    }

    fn mundo() -> Mundo {
        let mut c = crate::bd::en_memoria().unwrap();
        c.execute_batch(
            "INSERT INTO usuario(id,nombre) VALUES (1,'cajero');
             INSERT INTO ubicacion(id,nombre) VALUES (1,'Mostrador');
             INSERT INTO punto_venta(id,nombre) VALUES (1,'Caja 1');
             INSERT INTO config_fiscal(vigente_desde,modo_facturacion,creado_por) VALUES ('2026-01-01 00:00:00','SIN_FACTURA',1);",
        )
        .unwrap();
        caja::abrir_turno(&mut c, 1, 1, 10_000, T0).unwrap();
        let p = catalogo::crear_producto(
            &mut c,
            &catalogo::NuevoProducto { codigo_interno: "PARA500", nombre_comercial: "Paracetamol 500 mg", tipo: "MEDICAMENTO", categoria: "LIBRE", es_antimicrobiano: false, unidad_base: "tableta", precio_base_centavos: 150 },
            1, "2026-01-01 00:00:00",
        )
        .unwrap();
        let caja_x10 = catalogo::agregar_presentacion(&mut c, p.producto_id, "Caja x10", 10, 1_200, 1, "2026-01-01 00:00:00").unwrap();
        Mundo { c, producto: p.producto_id, base: p.presentacion_base_id, caja_x10 }
    }

    fn entrada(m: &mut Mundo, lote: &str, venc: &str, cant: i64, clave: &str) -> i64 {
        catalogo::registrar_entrada(
            &mut m.c,
            &catalogo::EntradaStock { producto_id: m.producto, numero_lote: lote, vencimiento: Some(venc), ubicacion_id: 1, cantidad_base: cant, tipo: "COMPRA", clave_operacion: clave },
            1, T0,
        )
        .unwrap()
    }

    fn vender(m: &mut Mundo, clave: &str, lineas: Vec<(i64, i64)>, total: i64) -> i64 {
        let turno: i64 = m.c.query_row("SELECT id FROM turno_caja WHERE estado='ABIERTO'", [], |f| f.get(0)).unwrap();
        confirmar_venta(
            &mut m.c,
            &NuevaVenta {
                clave_operacion: clave.into(), punto_venta_id: 1, turno_id: turno, usuario_id: 1, descuento: None, fidelidad: None,
                lineas: lineas.into_iter().map(|(presentacion_id, cantidad)| LineaVenta { presentacion_id, cantidad }).collect(),
                pagos: vec![PagoVenta { medio_pago_id: 1, monto_centavos: total, entregado_centavos: total, referencia: None }],
            },
            T1,
        )
        .unwrap()
        .venta_id
    }

    fn detalles(m: &Mundo, venta: i64) -> Vec<i64> {
        m.c.prepare("SELECT id FROM venta_detalle WHERE venta_id = ? ORDER BY linea").unwrap().query_map([venta], |f| f.get(0)).unwrap().map(|x| x.unwrap()).collect()
    }

    fn dev<'a>(clave: &'a str, venta: i64, lineas: Vec<(i64, i64)>) -> DevolucionNueva<'a> {
        DevolucionNueva {
            clave_operacion: clave, venta_id: venta, tipo: "DEVOLUCION", motivo: "El cliente se arrepintió",
            lineas: lineas.into_iter().map(|(venta_detalle_id, cantidad)| LineaDevuelta { venta_detalle_id, cantidad }).collect(),
            medio_pago_id: Some(1), referencia: None, autorizado_por: None,
        }
    }

    fn saldo(m: &Mundo, lote: i64) -> i64 {
        m.c.query_row("SELECT coalesce(sum(cantidad),0) FROM existencia WHERE lote_id=?", [lote], |f| f.get(0)).unwrap()
    }

    fn esperado(m: &Mundo) -> i64 {
        m.c.query_row("SELECT esperado_centavos FROM v_turno_efectivo", [], |f| f.get(0)).unwrap()
    }

    #[test]
    fn el_neto_acumulado_es_exacto() {
        // 3 unidades por Bs 1,00 (100): 33 + 33 + 34, sin perder un centavo.
        assert_eq!([1, 2, 3].map(|q| neto_acumulado(100, 3, q)), [33, 66, 100]);
        assert_eq!(neto_acumulado(0, 5, 2), 0);
    }

    #[test]
    fn devuelve_parte_a_su_lote_y_a_la_ubicacion_sin_venta_y_reembolsa_en_efectivo() {
        let mut m = mundo();
        let (base, x10) = (m.base, m.caja_x10);
        let a = entrada(&mut m, "A", "2027-01-31", 20, "e1");
        let b = entrada(&mut m, "B", "2027-06-30", 100, "e2");
        // 25 tabletas: 20 del lote A y 5 del B. Total 25 × 150 = 3.750.
        let v = vender(&mut m, "v1", vec![(base, 25)], 3_750);
        assert_eq!(esperado(&m), 13_750);
        let d = detalles(&m, v);
        // Devuelve 8: salen primero del último tramo (B, 5) y luego del A (3).
        let r = registrar(&mut m.c, &dev("d1", v, vec![(d[0], 8)]), 1, T2).unwrap();
        assert_eq!((r.reembolso_centavos, r.repetida), (1_200, false));
        assert_eq!(esperado(&m), 12_550); // el efectivo reembolsado baja lo esperado del turno
        // Ese stock no está en el Mostrador sino en Devoluciones, sin venta.
        let en_dev: i64 = m.c.query_row("SELECT coalesce(sum(e.cantidad),0) FROM existencia e JOIN ubicacion u ON u.id=e.ubicacion_id WHERE u.nombre='Devoluciones' AND u.permite_venta=0", [], |f| f.get(0)).unwrap();
        assert_eq!(en_dev, 8);
        assert_eq!(saldo(&m, a) + saldo(&m, b), 100 + 20 - 25 + 8);
        let por_lote: Vec<(String, i64)> = m.c.prepare("SELECT l.numero, sum(x.cantidad_base) FROM devolucion_detalle_lote x JOIN venta_detalle_lote t ON t.id=x.venta_detalle_lote_id JOIN lote l ON l.id=t.lote_id GROUP BY l.numero ORDER BY l.numero")
            .unwrap().query_map([], |f| Ok((f.get(0)?, f.get(1)?))).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(por_lote, vec![("A".to_string(), 3), ("B".to_string(), 5)]);
        // El resto se devuelve después y no más.
        assert!(registrar(&mut m.c, &dev("d2", v, vec![(d[0], 18)]), 1, T2).is_err());
        let r = registrar(&mut m.c, &dev("d3", v, vec![(d[0], 17)]), 1, T2).unwrap();
        assert_eq!(r.reembolso_centavos, 3_750 - 1_200);
        assert!(registrar(&mut m.c, &dev("d4", v, vec![(d[0], 1)]), 1, T2).is_err());
        assert_eq!(esperado(&m), 10_000);
    }

    #[test]
    fn la_misma_clave_no_devuelve_dos_veces() {
        let mut m = mundo();
        let (base, x10) = (m.base, m.caja_x10);
        entrada(&mut m, "A", "2027-01-31", 50, "e1");
        let v = vender(&mut m, "v1", vec![(x10, 2)], 2_400);
        let d = detalles(&m, v);
        let r1 = registrar(&mut m.c, &dev("d1", v, vec![(d[0], 1)]), 1, T2).unwrap();
        let r2 = registrar(&mut m.c, &dev("d1", v, vec![(d[0], 1)]), 1, T2).unwrap();
        assert!(r2.repetida);
        assert_eq!((r1.devolucion_id, r1.reembolso_centavos), (r2.devolucion_id, r2.reembolso_centavos));
        let n: i64 = m.c.query_row("SELECT count(*) FROM devolucion", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn validaciones_sin_dejar_nada_a_medias() {
        let mut m = mundo();
        let (base, x10) = (m.base, m.caja_x10);
        entrada(&mut m, "A", "2027-01-31", 50, "e1");
        let v = vender(&mut m, "v1", vec![(base, 10)], 1_500);
        let otra = vender(&mut m, "v2", vec![(base, 5)], 750);
        let d = detalles(&m, v);
        let d_otra = detalles(&m, otra);
        let mut sin_motivo = dev("x1", v, vec![(d[0], 1)]);
        sin_motivo.motivo = "  ";
        let mut sin_medio = dev("x2", v, vec![(d[0], 1)]);
        sin_medio.medio_pago_id = None;
        for (caso, n) in [
            ("sin motivo", sin_motivo),
            ("sin medio de pago", sin_medio),
            ("sin líneas", dev("x3", v, vec![])),
            ("cantidad cero", dev("x4", v, vec![(d[0], 0)])),
            ("más de lo vendido", dev("x5", v, vec![(d[0], 11)])),
            ("línea de otra venta", dev("x6", v, vec![(d_otra[0], 1)])),
            ("línea repetida", dev("x7", v, vec![(d[0], 1), (d[0], 1)])),
        ] {
            assert!(registrar(&mut m.c, &n, 1, T2).is_err(), "{caso} debía fallar");
        }
        let n: i64 = m.c.query_row("SELECT count(*) FROM devolucion", [], |f| f.get(0)).unwrap();
        let movs: i64 = m.c.query_row("SELECT count(*) FROM movimiento_stock WHERE tipo='DEVOLUCION_CLIENTE'", [], |f| f.get(0)).unwrap();
        assert_eq!((n, movs), (0, 0));
        // Sin turno abierto no se devuelve.
        let turno: i64 = m.c.query_row("SELECT id FROM turno_caja WHERE estado='ABIERTO'", [], |f| f.get(0)).unwrap();
        caja::cerrar_turno(&mut m.c, turno, 1, 10_000 + 1_500 + 750, None, T2).unwrap();
        assert!(registrar(&mut m.c, &dev("x8", v, vec![(d[0], 1)]), 1, T2).is_err());
    }

    #[test]
    fn la_anulacion_cubre_todo_y_la_venta_queda_anulada() {
        let mut m = mundo();
        let (base, x10) = (m.base, m.caja_x10);
        let a = entrada(&mut m, "A", "2027-01-31", 100, "e1");
        let v = vender(&mut m, "v1", vec![(x10, 1), (base, 3)], 1_200 + 450);
        assert_eq!(saldo(&m, a), 100 - 13);
        let mut anular = dev("a1", v, vec![]);
        anular.tipo = "ANULACION";
        anular.motivo = "Error al cobrar";
        let r = registrar(&mut m.c, &anular, 1, T2).unwrap();
        assert_eq!(r.reembolso_centavos, 1_650);
        let estado: String = m.c.query_row("SELECT estado FROM venta WHERE id=?", [v], |f| f.get(0)).unwrap();
        assert_eq!(estado, "ANULADA");
        assert_eq!(esperado(&m), 10_000);
        let en_dev: i64 = m.c.query_row("SELECT coalesce(sum(e.cantidad),0) FROM existencia e JOIN ubicacion u ON u.id=e.ubicacion_id WHERE u.nombre='Devoluciones'", [], |f| f.get(0)).unwrap();
        assert_eq!(en_dev, 13);
        // Una venta anulada no admite más devoluciones ni otra anulación.
        let d = detalles(&m, v);
        assert!(registrar(&mut m.c, &dev("d9", v, vec![(d[0], 1)]), 1, T2).is_err());
        let mut otra = dev("a2", v, vec![]);
        otra.tipo = "ANULACION";
        assert!(registrar(&mut m.c, &otra, 1, T2).is_err());
    }

    #[test]
    fn no_se_anula_una_venta_con_devoluciones_previas() {
        let mut m = mundo();
        let (base, x10) = (m.base, m.caja_x10);
        entrada(&mut m, "A", "2027-01-31", 100, "e1");
        let v = vender(&mut m, "v1", vec![(base, 10)], 1_500);
        let d = detalles(&m, v);
        registrar(&mut m.c, &dev("d1", v, vec![(d[0], 2)]), 1, T2).unwrap();
        let mut anular = dev("a1", v, vec![]);
        anular.tipo = "ANULACION";
        assert!(registrar(&mut m.c, &anular, 1, T2).is_err());
        let estado: String = m.c.query_row("SELECT estado FROM venta WHERE id=?", [v], |f| f.get(0)).unwrap();
        assert_eq!(estado, "COMPLETADA");
    }

    #[test]
    fn reembolso_por_tarjeta_pide_referencia_y_no_baja_el_efectivo() {
        let mut m = mundo();
        let (base, x10) = (m.base, m.caja_x10);
        entrada(&mut m, "A", "2027-01-31", 100, "e1");
        let v = vender(&mut m, "v1", vec![(base, 10)], 1_500);
        let d = detalles(&m, v);
        let tarjeta: i64 = m.c.query_row("SELECT id FROM medio_pago WHERE codigo='TARJETA'", [], |f| f.get(0)).unwrap();
        let mut a = dev("d1", v, vec![(d[0], 2)]);
        a.medio_pago_id = Some(tarjeta);
        assert!(registrar(&mut m.c, &a, 1, T2).is_err());
        a.referencia = Some("AUT-123");
        registrar(&mut m.c, &a, 1, T2).unwrap();
        assert_eq!(esperado(&m), 11_500);
    }

    #[test]
    fn consulta_de_ventas_y_detalle() {
        let mut m = mundo();
        let (base, x10) = (m.base, m.caja_x10);
        entrada(&mut m, "A", "2027-01-31", 100, "e1");
        let v = vender(&mut m, "v1", vec![(base, 10)], 1_500);
        let d = detalles(&m, v);
        registrar(&mut m.c, &dev("d1", v, vec![(d[0], 4)]), 1, T2).unwrap();
        let lista = listar_ventas(&m.c, "2026-12-01").unwrap();
        assert_eq!((lista.len(), lista[0].devuelto_centavos, lista[0].estado.as_str()), (1, 600, "COMPLETADA"));
        assert!(listar_ventas(&m.c, "2026-12-02").unwrap().is_empty());
        let det = detalle_venta(&m.c, v).unwrap();
        assert_eq!((det.lineas[0].cantidad, det.lineas[0].devuelta, det.devoluciones.len()), (10, 4, 1));
        assert!(!det.con_puntos_o_descuento);
        assert!(detalle_venta(&m.c, 999).is_err());
    }

    fn devolver_todo(m: &mut Mundo, venta: i64, cantidad: i64, clave: &str) {
        let d = detalles(m, venta);
        registrar(&mut m.c, &dev(clave, venta, vec![(d[0], cantidad)]), 1, T2).unwrap();
    }

    #[test]
    fn lo_devuelto_se_reingresa_al_mostrador_por_partes_y_sin_repetirse() {
        let mut m = mundo();
        let base = m.base;
        let a = entrada(&mut m, "A", "2027-01-31", 50, "e1");
        let v = vender(&mut m, "v1", vec![(base, 10)], 1_500);
        devolver_todo(&mut m, v, 6, "d1");
        let p = pendientes_de_revision(&m.c, T2).unwrap();
        assert_eq!((p.len(), p[0].cantidad, p[0].impedimento.clone()), (1, 6, None));
        assert_eq!(saldo(&m, a), 50 - 10 + 6);
        let vendible = |m: &Mundo| -> i64 { m.c.query_row("SELECT coalesce(sum(cantidad),0) FROM existencia WHERE ubicacion_id = 1", [], |f| f.get(0)).unwrap() };
        assert_eq!(vendible(&m), 40);
        reingresar(&mut m.c, a, 1, 4, "r1", 1, T2).unwrap();
        assert_eq!(vendible(&m), 44);
        // El mismo reintento no mueve nada otra vez.
        reingresar(&mut m.c, a, 1, 4, "r1", 1, T2).unwrap();
        assert_eq!(vendible(&m), 44);
        // Quedan 2 por revisar: no se reingresan más de las que hay.
        assert!(reingresar(&mut m.c, a, 1, 3, "r2", 1, T2).is_err());
        reingresar(&mut m.c, a, 1, 2, "r3", 1, T2).unwrap();
        assert!(pendientes_de_revision(&m.c, T2).unwrap().is_empty());
        assert_eq!(saldo(&m, a), 46);
        // Los movimientos quedan emparejados (salida y entrada) como traslados.
        let n: i64 = m.c.query_row("SELECT count(*) FROM movimiento_stock WHERE tipo='TRASLADO'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 4);
    }

    #[test]
    fn el_reingreso_se_frena_con_lote_vencido_destino_sin_venta_o_cantidad_invalida() {
        let mut m = mundo();
        let base = m.base;
        let a = entrada(&mut m, "A", "2027-01-31", 50, "e1");
        let v = vender(&mut m, "v1", vec![(base, 10)], 1_500);
        devolver_todo(&mut m, v, 5, "d1");
        let dev_id: i64 = m.c.query_row("SELECT id FROM ubicacion WHERE nombre='Devoluciones'", [], |f| f.get(0)).unwrap();
        assert!(reingresar(&mut m.c, a, dev_id, 1, "x1", 1, T2).is_err()); // destino sin venta
        assert!(reingresar(&mut m.c, a, 99, 1, "x2", 1, T2).is_err()); // destino inexistente
        assert!(reingresar(&mut m.c, a, 1, 0, "x3", 1, T2).is_err());
        assert!(reingresar(&mut m.c, 999, 1, 1, "x4", 1, T2).is_err());
        // En cuarentena o vencido solo se da de baja.
        m.c.execute("UPDATE lote SET estado='CUARENTENA' WHERE id=?", [a]).unwrap();
        assert!(pendientes_de_revision(&m.c, T2).unwrap()[0].impedimento.is_some());
        assert!(reingresar(&mut m.c, a, 1, 1, "x5", 1, T2).is_err());
        m.c.execute("UPDATE lote SET estado='DISPONIBLE' WHERE id=?", [a]).unwrap();
        let tarde = "2027-02-15 15:00:00";
        assert!(pendientes_de_revision(&m.c, tarde).unwrap()[0].impedimento.as_deref().unwrap().contains("vencido"));
        assert!(reingresar(&mut m.c, a, 1, 1, "x6", 1, tarde).is_err());
        let n: i64 = m.c.query_row("SELECT count(*) FROM movimiento_stock WHERE tipo='TRASLADO'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn lo_devuelto_y_revisado_se_puede_dar_de_baja_desde_devoluciones() {
        let mut m = mundo();
        let base = m.base;
        let a = entrada(&mut m, "A", "2027-01-31", 50, "e1");
        let v = vender(&mut m, "v1", vec![(base, 10)], 1_500);
        devolver_todo(&mut m, v, 5, "d1");
        let dev_id: i64 = m.c.query_row("SELECT id FROM ubicacion WHERE nombre='Devoluciones'", [], |f| f.get(0)).unwrap();
        let baja = crate::aplicacion::stock::Ajuste { lote_id: a, ubicacion_id: dev_id, tipo: "BAJA_DANO", cantidad: 5, motivo: Some("Envase abierto"), clave_operacion: "b1" };
        crate::aplicacion::stock::ajustar(&mut m.c, &baja, 1, T2).unwrap();
        assert!(pendientes_de_revision(&m.c, T2).unwrap().is_empty());
    }

    #[test]
    fn devolver_una_venta_con_canje_restituye_y_revierte_puntos() {
        use crate::aplicacion::venta::Fidelidad;
        let mut m = mundo();
        entrada(&mut m, "A", "2027-06-30", 100, "e1");
        let d = puntos::DatosCliente { tipo_documento: "CI", numero_documento: "1", complemento: "", nombre: "Ana", telefono: None, email: None, acepta_programa: true };
        let ana = puntos::crear_cliente(&mut m.c, &d, 1, T0).unwrap();
        let cuenta = puntos::cuenta_de_cliente(&m.c, ana).unwrap().unwrap();
        puntos::ajustar(&mut m.c, ana, 300, "Inicial", "aj", 1, T0).unwrap();
        // 20 tabletas = 30,00 con 100 puntos (10,00) de canje: paga 20,00 y gana 2 puntos.
        let turno: i64 = m.c.query_row("SELECT id FROM turno_caja WHERE estado='ABIERTO'", [], |f| f.get(0)).unwrap();
        let v = confirmar_venta(
            &mut m.c,
            &NuevaVenta {
                clave_operacion: "v".into(), punto_venta_id: 1, turno_id: turno, usuario_id: 1, descuento: None,
                fidelidad: Some(Fidelidad { cliente_id: ana, canje_puntos: 100 }),
                lineas: vec![LineaVenta { presentacion_id: m.base, cantidad: 20 }],
                pagos: vec![PagoVenta { medio_pago_id: 1, monto_centavos: 2000, entregado_centavos: 2000, referencia: None }],
            },
            T1,
        )
        .unwrap()
        .venta_id;
        assert_eq!(puntos::disponible(&m.c, cuenta, T1).unwrap(), 202);
        let linea = detalles(&m, v)[0];
        // Media venta: vuelven 50 puntos (5,00), se reembolsan 15,00 - 5,00 y se conserva 1 de los 2 ganados.
        let r = registrar(&mut m.c, &dev("d1", v, vec![(linea, 10)]), 1, T2).unwrap();
        assert_eq!(r.reembolso_centavos, 1000);
        assert_eq!(puntos::disponible(&m.c, cuenta, T2).unwrap(), 202 + 50 - 1);
        // El resto: vuelven los 50 que faltaban y se revierte el otro punto. Queda como al principio.
        let r = registrar(&mut m.c, &dev("d2", v, vec![(linea, 10)]), 1, T2).unwrap();
        assert_eq!(r.reembolso_centavos, 1000);
        assert_eq!(puntos::disponible(&m.c, cuenta, T2).unwrap(), 300);
        // Los puntos restituidos conservan el vencimiento del crédito que se había canjeado.
        let vence: Vec<Option<String>> = m.c.prepare("SELECT DISTINCT vence_el FROM movimiento_puntos WHERE tipo = 'RESTITUCION_CANJE'").unwrap()
            .query_map([], |f| f.get(0)).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(vence, vec![Some("2027-12-01".to_string())]);
    }
}
