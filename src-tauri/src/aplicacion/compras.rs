//! Proveedores y compras (módulo 006): borrador, recepción por lotes y confirmación con costos.
//!
//! La confirmación ocurre en una transacción `BEGIN IMMEDIATE` (como la venta): crea o reutiliza los
//! lotes, inserta un movimiento `COMPRA` por lote con su parte del costo, une cada uno con su línea,
//! pasa la compra a `CONFIRMADA` y consulta `v_compra_descuadre`; si devuelve filas, se deshace todo.
//!
//! Fuera de este corte: productos con libro de control (necesitan autorización de ingreso y asiento),
//! cadena de frío (temperatura al recibir), pagos y devoluciones al proveedor.

use super::auditoria::{self, Evento};
use super::{escritura, requerir_texto};
use crate::dominio::descuentos::prorratear;
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::json;

// ---------------------------------------------------------------- Proveedores

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaProveedor {
    pub proveedor_id: i64,
    pub nombre: String,
    pub nit: Option<String>,
    pub telefono: Option<String>,
    pub email: Option<String>,
    pub activo: bool,
}

pub fn listar_proveedores(c: &Connection, incluir_inactivos: bool) -> Resultado<Vec<FilaProveedor>> {
    let mut st = c.prepare(
        "SELECT id, nombre, nit, telefono, email, activo FROM proveedor WHERE (? = 1 OR activo = 1) ORDER BY activo DESC, nombre COLLATE NOCASE",
    )?;
    let filas = st
        .query_map([incluir_inactivos as i64], |f| {
            Ok(FilaProveedor { proveedor_id: f.get(0)?, nombre: f.get(1)?, nit: f.get(2)?, telefono: f.get(3)?, email: f.get(4)?, activo: f.get::<_, i64>(5)? != 0 })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

pub struct DatosProveedor<'a> {
    pub nombre: &'a str,
    pub nit: Option<&'a str>,
    pub telefono: Option<&'a str>,
    pub email: Option<&'a str>,
}

fn limpio(o: Option<&str>) -> Option<String> {
    o.map(str::trim).filter(|t| !t.is_empty()).map(String::from)
}

fn validar_proveedor(c: &Connection, d: &DatosProveedor, id: Option<i64>) -> Resultado<()> {
    requerir_texto(d.nombre, "El nombre del proveedor")?;
    let otro = id.unwrap_or(-1);
    let por_nombre: Option<String> =
        c.query_row("SELECT nombre FROM proveedor WHERE nombre = ? COLLATE NOCASE AND id <> ?", params![d.nombre.trim(), otro], |f| f.get(0)).optional()?;
    if por_nombre.is_some() {
        return Err(ErrorApp::Validacion("Ya existe un proveedor con ese nombre".into()));
    }
    if let Some(nit) = limpio(d.nit) {
        let dueno: Option<String> = c.query_row("SELECT nombre FROM proveedor WHERE nit = ? AND id <> ?", params![nit, otro], |f| f.get(0)).optional()?;
        if let Some(n) = dueno {
            return Err(ErrorApp::Validacion(format!("Ese NIT ya pertenece al proveedor {n}")));
        }
    }
    Ok(())
}

pub fn crear_proveedor(c: &mut Connection, d: &DatosProveedor, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    let tx = escritura(c)?;
    validar_proveedor(&tx, d, None)?;
    tx.execute(
        "INSERT INTO proveedor(nombre, nit, telefono, email) VALUES (?,?,?,?)",
        params![d.nombre.trim(), limpio(d.nit), limpio(d.telefono), limpio(d.email)],
    )?;
    let id = tx.last_insert_rowid();
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "PROVEEDOR_CREADO").entidad("proveedor", id).detalle(json!({ "nombre": d.nombre.trim() })), ahora)?;
    tx.commit()?;
    Ok(id)
}

pub fn editar_proveedor(c: &mut Connection, id: i64, d: &DatosProveedor, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    let existe: i64 = tx.query_row("SELECT count(*) FROM proveedor WHERE id = ?", [id], |f| f.get(0))?;
    if existe == 0 {
        return Err(ErrorApp::NoEncontrado("Proveedor no encontrado".into()));
    }
    validar_proveedor(&tx, d, Some(id))?;
    tx.execute(
        "UPDATE proveedor SET nombre = ?, nit = ?, telefono = ?, email = ? WHERE id = ?",
        params![d.nombre.trim(), limpio(d.nit), limpio(d.telefono), limpio(d.email), id],
    )?;
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "PROVEEDOR_EDITADO").entidad("proveedor", id), ahora)?;
    tx.commit()?;
    Ok(())
}

pub fn cambiar_activo_proveedor(c: &mut Connection, id: i64, activo: bool, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    let n = tx.execute("UPDATE proveedor SET activo = ? WHERE id = ?", params![activo as i64, id])?;
    if n == 0 {
        return Err(ErrorApp::NoEncontrado("Proveedor no encontrado".into()));
    }
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), if activo { "PROVEEDOR_ACTIVADO" } else { "PROVEEDOR_DESACTIVADO" }).entidad("proveedor", id), ahora)?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------- Borrador

pub struct Cabecera<'a> {
    pub proveedor_id: i64,
    /// `FACTURA`, `NOTA_ENTREGA` u `OTRO`.
    pub doc_tipo: &'a str,
    pub doc_numero: &'a str,
    /// CUF o número de autorización; obligatorio en facturas.
    pub doc_autorizacion: Option<&'a str>,
    pub doc_fecha: &'a str,
    /// Lo que dice el documento; debe coincidir con la suma de las líneas menos el descuento global (CP5).
    pub total_documento_centavos: i64,
    /// Descuento sobre el total del documento; se prorratea en los netos de las líneas al guardar (CP13).
    pub descuento_global_centavos: i64,
    /// `CONTADO` o `CREDITO`.
    pub condicion: &'a str,
    pub pagar_hasta: Option<&'a str>,
    pub observacion: Option<&'a str>,
}

pub struct LineaNueva {
    pub presentacion_id: i64,
    pub cantidad: i64,
    pub bonificacion: i64,
    pub costo_bruto_centavos: i64,
    pub descuento_centavos: i64,
    /// Décimas de °C medidas al recibir; obligatoria en productos de cadena de frío (CF1).
    pub temperatura_dc: Option<i64>,
}

fn fecha_valida(c: &Connection, f: &str) -> Resultado<bool> {
    Ok(c.query_row("SELECT ?1 IS date(?1)", [f], |r| r.get::<_, i64>(0))? != 0)
}

/// Crea o reemplaza un borrador (con `compra_id`). No mueve stock. Devuelve el id de la compra.
pub fn guardar_borrador(c: &mut Connection, compra_id: Option<i64>, cab: &Cabecera, lineas: &[LineaNueva], usuario_id: i64, ahora: &str) -> Resultado<i64> {
    if !matches!(cab.doc_tipo, "FACTURA" | "NOTA_ENTREGA" | "OTRO") {
        return Err(ErrorApp::Validacion("Tipo de documento no válido".into()));
    }
    requerir_texto(cab.doc_numero, "El número del documento")?;
    if cab.doc_tipo == "FACTURA" && limpio(cab.doc_autorizacion).is_none() {
        return Err(ErrorApp::Validacion("Una factura necesita su CUF o número de autorización".into()));
    }
    if !matches!(cab.condicion, "CONTADO" | "CREDITO") {
        return Err(ErrorApp::Validacion("La condición debe ser contado o crédito".into()));
    }
    if lineas.is_empty() {
        return Err(ErrorApp::Validacion("Agregue al menos una línea".into()));
    }
    if cab.descuento_global_centavos < 0 {
        return Err(ErrorApp::Validacion("El descuento global no puede ser negativo".into()));
    }
    let tx = escritura(c)?;
    if !fecha_valida(&tx, cab.doc_fecha)? {
        return Err(ErrorApp::Validacion("La fecha del documento no es válida".into()));
    }
    let hoy: String = tx.query_row("SELECT date(?, '-4 hours')", [ahora], |f| f.get(0))?;
    if cab.doc_fecha > hoy.as_str() {
        return Err(ErrorApp::Validacion("La fecha del documento no puede ser posterior a hoy".into()));
    }
    let pagar_hasta = limpio(cab.pagar_hasta);
    if cab.condicion == "CREDITO" {
        match &pagar_hasta {
            None => return Err(ErrorApp::Validacion("Una compra a crédito necesita su fecha de pago".into())),
            Some(f) if !fecha_valida(&tx, f)? => return Err(ErrorApp::Validacion("La fecha de pago no es válida".into())),
            _ => {}
        }
    }
    let activo: Option<i64> = tx.query_row("SELECT activo FROM proveedor WHERE id = ?", [cab.proveedor_id], |f| f.get(0)).optional()?;
    match activo {
        None => return Err(ErrorApp::NoEncontrado("Proveedor no encontrado".into())),
        Some(0) => return Err(ErrorApp::Validacion("El proveedor está inactivo".into())),
        _ => {}
    }
    if let Some(id) = compra_id {
        let estado: Option<String> = tx.query_row("SELECT estado FROM compra WHERE id = ?", [id], |f| f.get(0)).optional()?;
        match estado.as_deref() {
            None => return Err(ErrorApp::NoEncontrado("Compra no encontrada".into())),
            Some("BORRADOR") => {}
            Some(_) => return Err(ErrorApp::Validacion("Solo se edita una compra en borrador".into())),
        }
    }
    let repetida: i64 = tx.query_row(
        "SELECT count(*) FROM compra WHERE proveedor_id = ? AND doc_tipo = ? AND doc_numero = ? AND estado <> 'CANCELADA' AND id <> ?",
        params![cab.proveedor_id, cab.doc_tipo, cab.doc_numero.trim(), compra_id.unwrap_or(-1)],
        |f| f.get(0),
    )?;
    if repetida > 0 {
        return Err(ErrorApp::Validacion("Ya hay una compra registrada con ese documento de ese proveedor".into()));
    }

    // Líneas: se calcula todo en la aplicación y la base lo vuelve a comprobar (CP3 y CP4).
    struct Cal {
        producto_id: i64,
        presentacion_id: i64,
        factor: i64,
        cantidad: i64,
        bonif: i64,
        base: i64,
        bruto: i64,
        desc: i64,
        temperatura: Option<i64>,
    }
    let mut cal = Vec::with_capacity(lineas.len());
    let mut suma_neto = 0i64;
    for (i, l) in lineas.iter().enumerate() {
        let n = i + 1;
        let fila: Option<(i64, i64, i64, i64, Option<String>, i64)> = tx
            .query_row(
                "SELECT pr.producto_id, pr.factor, pr.activo, p.cadena_frio, cc.libro, p.activo
                 FROM presentacion pr JOIN producto p ON p.id = pr.producto_id JOIN categoria_control cc ON cc.id = p.categoria_control_id
                 WHERE pr.id = ?",
                [l.presentacion_id],
                |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?, f.get(4)?, f.get(5)?)),
            )
            .optional()?;
        let (producto_id, factor, pres_activa, frio, libro, prod_activo) = fila.ok_or_else(|| ErrorApp::NoEncontrado(format!("Línea {n}: la presentación no existe")))?;
        if pres_activa == 0 || prod_activo == 0 {
            return Err(ErrorApp::Validacion(format!("Línea {n}: el producto o su presentación están inactivos")));
        }
        if libro.is_some() {
            return Err(ErrorApp::NoSoportado(format!("Línea {n}: la compra de productos con libro de control necesita su autorización de ingreso (Fase 4)")));
        }
        if frio != 0 && l.temperatura_dc.is_none() {
            return Err(ErrorApp::Validacion(format!("Línea {n}: el producto es de cadena de frío; anote la temperatura al recibir")));
        }
        if l.cantidad < 1 {
            return Err(ErrorApp::Validacion(format!("Línea {n}: la cantidad debe ser 1 o más")));
        }
        if l.bonificacion < 0 || l.costo_bruto_centavos < 0 || l.descuento_centavos < 0 {
            return Err(ErrorApp::Validacion(format!("Línea {n}: los valores no pueden ser negativos")));
        }
        if l.descuento_centavos > l.costo_bruto_centavos {
            return Err(ErrorApp::Validacion(format!("Línea {n}: el descuento supera el costo")));
        }
        suma_neto += l.costo_bruto_centavos - l.descuento_centavos;
        cal.push(Cal {
            producto_id,
            presentacion_id: l.presentacion_id,
            factor,
            cantidad: l.cantidad,
            bonif: l.bonificacion,
            base: (l.cantidad + l.bonificacion) * factor,
            bruto: l.costo_bruto_centavos,
            desc: l.descuento_centavos,
            temperatura: if frio != 0 { l.temperatura_dc } else { None },
        });
    }
    if cab.descuento_global_centavos > suma_neto {
        return Err(ErrorApp::Validacion("El descuento global supera la suma de las líneas".into()));
    }
    // CP13: el descuento global baja el neto de cada línea, así el costo de cada lote ya lo incluye.
    let partes = prorratear(cab.descuento_global_centavos, &cal.iter().map(|l| l.bruto - l.desc).collect::<Vec<_>>());
    for (l, parte) in cal.iter_mut().zip(partes) {
        l.desc += parte;
    }
    let suma_neto = suma_neto - cab.descuento_global_centavos;
    if cab.total_documento_centavos != suma_neto {
        return Err(ErrorApp::Validacion(format!(
            "El total del documento ({}) no coincide con la suma de las líneas menos el descuento global ({})",
            centavos_a_bs(cab.total_documento_centavos),
            centavos_a_bs(suma_neto)
        )));
    }

    let id = match compra_id {
        Some(id) => {
            tx.execute(
                "UPDATE compra SET proveedor_id=?, doc_tipo=?, doc_numero=?, doc_autorizacion=?, doc_fecha=?, total_documento_centavos=?,
                                   condicion=?, pagar_hasta=?, observacion=? WHERE id = ?",
                params![cab.proveedor_id, cab.doc_tipo, cab.doc_numero.trim(), limpio(cab.doc_autorizacion), cab.doc_fecha, suma_neto,
                        cab.condicion, if cab.condicion == "CREDITO" { pagar_hasta.clone() } else { None }, limpio(cab.observacion), id],
            )?;
            tx.execute("DELETE FROM compra_detalle WHERE compra_id = ?", [id])?;
            id
        }
        None => {
            tx.execute(
                "INSERT INTO compra(proveedor_id, doc_tipo, doc_numero, doc_autorizacion, doc_fecha, total_documento_centavos, condicion, pagar_hasta,
                                    estado, creado_por, creado_en, observacion)
                 VALUES (?,?,?,?,?,?,?,?, 'BORRADOR', ?, ?, ?)",
                params![cab.proveedor_id, cab.doc_tipo, cab.doc_numero.trim(), limpio(cab.doc_autorizacion), cab.doc_fecha, suma_neto, cab.condicion,
                        if cab.condicion == "CREDITO" { pagar_hasta.clone() } else { None }, usuario_id, ahora, limpio(cab.observacion)],
            )?;
            tx.last_insert_rowid()
        }
    };
    for (i, l) in cal.iter().enumerate() {
        tx.execute(
            "INSERT INTO compra_detalle(compra_id, linea, producto_id, presentacion_id, factor, cantidad_presentacion, bonificacion_presentacion,
                                        cantidad_base, costo_bruto_centavos, descuento_centavos, costo_neto_centavos, temperatura_dc)
             VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            params![id, (i + 1) as i64, l.producto_id, l.presentacion_id, l.factor, l.cantidad, l.bonif, l.base, l.bruto, l.desc, l.bruto - l.desc, l.temperatura],
        )?;
    }
    tx.commit()?;
    Ok(id)
}

fn centavos_a_bs(c: i64) -> String {
    format!("Bs {}.{:02}", c / 100, (c % 100).abs())
}

pub fn cancelar(c: &mut Connection, compra_id: i64, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    let estado: Option<String> = tx.query_row("SELECT estado FROM compra WHERE id = ?", [compra_id], |f| f.get(0)).optional()?;
    match estado.as_deref() {
        None => return Err(ErrorApp::NoEncontrado("Compra no encontrada".into())),
        Some("BORRADOR") => {}
        Some(_) => return Err(ErrorApp::Validacion("Solo se cancela una compra en borrador; una confirmada se corrige con una devolución al proveedor".into())),
    }
    tx.execute("UPDATE compra SET estado = 'CANCELADA' WHERE id = ?", [compra_id])?;
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "COMPRA_CANCELADA").entidad("compra", compra_id), ahora)?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------- Confirmación

pub struct LoteRecibido<'a> {
    pub numero: &'a str,
    pub vencimiento: Option<&'a str>,
    pub cantidad_base: i64,
}

pub struct Recepcion<'a> {
    pub linea: i64,
    pub ubicacion_id: i64,
    pub lotes: Vec<LoteRecibido<'a>>,
}

/// Reparte `total` entre las cantidades de forma proporcional y exacta: los primeros por piso y el último
/// con lo que queda, para que la suma de los lotes sea el costo de la línea (CP6).
fn repartir(total: i64, cantidades: &[i64]) -> Vec<i64> {
    let suma: i64 = cantidades.iter().sum();
    let mut acumulado = 0;
    cantidades
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let parte = if i + 1 == cantidades.len() { total - acumulado } else { total * q / suma };
            acumulado += parte;
            parte
        })
        .collect()
}

fn texto_problema(p: &str) -> &str {
    match p {
        "SIN_LINEAS" => "la compra no tiene líneas",
        "TOTAL_DOCUMENTO_NO_COINCIDE" => "el total del documento no coincide con las líneas",
        "FECHA_DOCUMENTO_FUTURA" => "la fecha del documento es posterior a la recepción",
        "LOTES_NO_COINCIDEN_CON_LA_CANTIDAD" => "los lotes no suman la cantidad de la línea",
        "COSTO_DE_LOTES_NO_COINCIDE" => "el costo de los lotes no suma el de la línea",
        "VIDA_UTIL_INSUFICIENTE" => "un lote vence antes de la vida útil mínima",
        "TEMPERATURA_FALTANTE" => "falta la temperatura de un producto de cadena de frío",
        "FRIO_FUERA_DE_RANGO_EN_UBICACION_GENERAL" => "un producto de cadena de frío fuera de temperatura se recibió en una ubicación general",
        "COSTO_FUERA_DE_TOLERANCIA" => "el costo varía demasiado frente a la compra anterior",
        otro => otro,
    }
}

/// Lote existente con el mismo número y vencimiento (regla L2) o uno nuevo.
fn obtener_o_crear_lote(tx: &Transaction, producto_id: i64, numero: &str, vencimiento: Option<&str>) -> Resultado<i64> {
    let existente: Option<(i64, Option<String>, String)> = tx
        .query_row(
            "SELECT id, fecha_vencimiento, estado FROM lote WHERE producto_id = ? AND numero = ? AND estado <> 'ANULADO'",
            params![producto_id, numero],
            |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)),
        )
        .optional()?;
    match existente {
        Some((id, venc, estado)) => {
            if venc.as_deref() != vencimiento {
                return Err(ErrorApp::Validacion(format!(
                    "El lote {numero} ya existe con otro vencimiento ({}): revise antes de recibirlo",
                    venc.unwrap_or_else(|| "sin fecha".into())
                )));
            }
            if estado != "DISPONIBLE" {
                return Err(ErrorApp::Validacion(format!("El lote {numero} existe en estado {estado}: resuélvalo antes de recibir más de ese lote")));
            }
            Ok(id)
        }
        None => {
            tx.execute("INSERT INTO lote(producto_id, numero, fecha_vencimiento) VALUES (?,?,?)", params![producto_id, numero, vencimiento])?;
            Ok(tx.last_insert_rowid())
        }
    }
}

struct LineaGuardada {
    id: i64,
    linea: i64,
    producto_id: i64,
    cant_pres: i64,
    bonif: i64,
    base: i64,
    neto: i64,
    costo_ref: Option<i64>,
    maneja_venc: bool,
    /// Cadena de frío recibida fuera del rango configurado: debe ir a cuarentena (CF2).
    frio_fuera_de_rango: bool,
}

/// Recibe la mercadería y confirma la compra. `excepcion_motivo` autoriza, bajo responsabilidad de quien
/// confirma, las líneas que incumplen la vida útil mínima o el salto de costo permitido (CP9 y CT5).
pub fn confirmar(c: &mut Connection, compra_id: i64, recepcion: &[Recepcion], excepcion_motivo: Option<&str>, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    let (estado, proveedor_id, doc_tipo, doc_numero, total): (String, i64, String, String, i64) = tx
        .query_row("SELECT estado, proveedor_id, doc_tipo, doc_numero, total_documento_centavos FROM compra WHERE id = ?", [compra_id], |f| {
            Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?, f.get(4)?))
        })
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Compra no encontrada".into()))?;
    if estado != "BORRADOR" {
        return Err(ErrorApp::Validacion("La compra ya está confirmada o cancelada".into()));
    }
    let hoy: String = tx.query_row("SELECT date(?, '-4 hours')", [ahora], |f| f.get(0))?;
    let (vida_min, tolerancia): (i64, i64) = tx.query_row("SELECT vida_util_minima_dias, tolerancia_costo_pb FROM config_compra WHERE id = 1", [], |f| Ok((f.get(0)?, f.get(1)?)))?;
    let limite_vida: String = tx.query_row("SELECT date(?, '+' || ? || ' days')", params![hoy, vida_min], |f| f.get(0))?;

    let lineas: Vec<LineaGuardada> = tx
        .prepare(
            "SELECT d.id, d.linea, d.producto_id, d.cantidad_presentacion, d.bonificacion_presentacion, d.cantidad_base, d.costo_neto_centavos,
                    d.costo_ref_centavos, p.maneja_vencimiento,
                    p.cadena_frio = 1 AND d.temperatura_dc IS NOT NULL AND (d.temperatura_dc < cf.frio_min_dc OR d.temperatura_dc > cf.frio_max_dc)
             FROM compra_detalle d JOIN producto p ON p.id = d.producto_id CROSS JOIN config_compra cf
             WHERE d.compra_id = ? ORDER BY d.linea",
        )?
        .query_map([compra_id], |f| {
            Ok(LineaGuardada { id: f.get(0)?, linea: f.get(1)?, producto_id: f.get(2)?, cant_pres: f.get(3)?, bonif: f.get(4)?, base: f.get(5)?,
                               neto: f.get(6)?, costo_ref: f.get(7)?, maneja_venc: f.get::<_, i64>(8)? != 0, frio_fuera_de_rango: f.get::<_, i64>(9)? != 0 })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if lineas.is_empty() {
        return Err(ErrorApp::Validacion("La compra no tiene líneas".into()));
    }
    let motivo = excepcion_motivo.map(str::trim).filter(|m| !m.is_empty());

    // 1) Validar toda la recepción antes de tocar nada, y detectar lo que pide una excepción.
    let mut pendientes_de_excepcion = vec![];
    let mut con_excepcion = vec![];
    for l in &lineas {
        let r = recepcion.iter().find(|r| r.linea == l.linea).ok_or_else(|| ErrorApp::Validacion(format!("Falta recibir la línea {}", l.linea)))?;
        if r.lotes.is_empty() || r.lotes.iter().any(|x| x.cantidad_base < 1) {
            return Err(ErrorApp::Validacion(format!("Línea {}: cada lote debe tener una cantidad de 1 o más", l.linea)));
        }
        let recibido: i64 = r.lotes.iter().map(|x| x.cantidad_base).sum();
        if recibido != l.base {
            return Err(ErrorApp::Validacion(format!("Línea {}: los lotes suman {recibido} y la línea indica {} (unidad base)", l.linea, l.base)));
        }
        let ubic: Option<(i64, String)> = tx.query_row("SELECT activo, tipo FROM ubicacion WHERE id = ?", [r.ubicacion_id], |f| Ok((f.get(0)?, f.get(1)?))).optional()?;
        match ubic {
            Some((1, tipo)) => {
                if l.frio_fuera_de_rango && tipo == "GENERAL" {
                    return Err(ErrorApp::Validacion(format!(
                        "Línea {}: llegó fuera del rango de temperatura; recíbala en una ubicación de cuarentena para decidir qué hacer",
                        l.linea
                    )));
                }
            }
            _ => return Err(ErrorApp::Validacion(format!("Línea {}: la ubicación no existe o está inactiva", l.linea))),
        }
        let mut vistos = vec![];
        let mut incumple_vida = false;
        for x in &r.lotes {
            requerir_texto(x.numero, &format!("Línea {}: el número de lote", l.linea))?;
            if vistos.contains(&x.numero.trim().to_lowercase()) {
                return Err(ErrorApp::Validacion(format!("Línea {}: el lote {} está repetido", l.linea, x.numero.trim())));
            }
            vistos.push(x.numero.trim().to_lowercase());
            let venc = x.vencimiento.map(str::trim).filter(|v| !v.is_empty());
            match venc {
                None if l.maneja_venc => return Err(ErrorApp::Validacion(format!("Línea {}: el lote {} necesita fecha de vencimiento", l.linea, x.numero.trim()))),
                Some(v) if !fecha_valida(&tx, v)? => return Err(ErrorApp::Validacion(format!("Línea {}: el vencimiento del lote {} no es una fecha válida", l.linea, x.numero.trim()))),
                Some(v) if v < hoy.as_str() => return Err(ErrorApp::Validacion(format!("Línea {}: el lote {} ya está vencido; no se recibe", l.linea, x.numero.trim()))),
                Some(v) if vida_min > 0 && v < limite_vida.as_str() => incumple_vida = true,
                _ => {}
            }
        }
        let unidades = l.cant_pres + l.bonif;
        let salto = l.costo_ref.is_some_and(|rf| l.neto > 0 && (l.neto - rf * unidades).abs() * 10_000 > tolerancia * rf * unidades);
        if incumple_vida || salto {
            let mut causas = vec![];
            if incumple_vida {
                causas.push(format!("vence antes de {vida_min} días de vida útil"));
            }
            if salto {
                causas.push("el costo varía más de lo permitido frente a la compra anterior".to_string());
            }
            if motivo.is_some() {
                con_excepcion.push(l.id);
            } else {
                pendientes_de_excepcion.push(format!("línea {}: {}", l.linea, causas.join(" y ")));
            }
        }
    }
    if !pendientes_de_excepcion.is_empty() {
        return Err(ErrorApp::Validacion(format!(
            "Requiere una excepción con motivo ({}). Si es correcto, confirme indicando el motivo",
            pendientes_de_excepcion.join("; ")
        )));
    }
    for id in &con_excepcion {
        tx.execute("UPDATE compra_detalle SET excepcion_usuario_id = ?, excepcion_motivo = ? WHERE id = ?", params![usuario_id, motivo, id])?;
    }

    // 2) Recibir: un movimiento COMPRA por lote, con su parte exacta del costo.
    for l in &lineas {
        let r = recepcion.iter().find(|r| r.linea == l.linea).expect("validado arriba");
        let partes = repartir(l.neto, &r.lotes.iter().map(|x| x.cantidad_base).collect::<Vec<_>>());
        for (i, (x, costo)) in r.lotes.iter().zip(partes).enumerate() {
            let venc = x.vencimiento.map(str::trim).filter(|v| !v.is_empty());
            let lote_id = obtener_o_crear_lote(&tx, l.producto_id, x.numero.trim(), venc)?;
            tx.execute(
                "INSERT INTO movimiento_stock(lote_id, ubicacion_id, tipo, cantidad, costo_total_centavos, referencia_tipo, referencia_id,
                                              clave_operacion, usuario_id, fecha_hora)
                 VALUES (?,?,'COMPRA',?,?,'COMPRA_DETALLE',?,?,?,?)",
                params![lote_id, r.ubicacion_id, x.cantidad_base, costo, l.id, format!("compra-{compra_id}-l{}-{}", l.linea, i + 1), usuario_id, ahora],
            )?;
            let mov = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO compra_detalle_lote(compra_detalle_id, lote_id, ubicacion_id, cantidad_base, costo_centavos, movimiento_stock_id) VALUES (?,?,?,?,?,?)",
                params![l.id, lote_id, r.ubicacion_id, x.cantidad_base, costo, mov],
            )?;
        }
    }
    tx.execute("UPDATE compra SET estado = 'CONFIRMADA', confirmado_por = ?, confirmado_en = ? WHERE id = ?", params![usuario_id, ahora, compra_id])?;

    // 3) La vista detecta lo que los triggers no pueden: totales, lotes completos y costos.
    let mut st = tx.prepare("SELECT problema FROM v_compra_descuadre WHERE compra_id = ?")?;
    let problemas = st.query_map([compra_id], |f| f.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    drop(st);
    if !problemas.is_empty() {
        let legible: Vec<String> = problemas.iter().map(|p| texto_problema(p).to_string()).collect();
        return Err(ErrorApp::Validacion(format!("La compra no pasó la verificación: {}", legible.join("; "))));
    }
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "COMPRA_CONFIRMADA").entidad("compra", compra_id).detalle(json!({
            "proveedorId": proveedor_id, "documento": format!("{doc_tipo} {doc_numero}"), "totalCentavos": total, "conExcepcion": !con_excepcion.is_empty()
        })),
        ahora,
    )?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------- Consulta

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaCompra {
    pub compra_id: i64,
    pub proveedor_id: i64,
    pub proveedor: String,
    pub doc_tipo: String,
    pub doc_numero: String,
    pub doc_autorizacion: Option<String>,
    pub doc_fecha: String,
    pub total_centavos: i64,
    pub condicion: String,
    pub pagar_hasta: Option<String>,
    pub estado: String,
    pub observacion: Option<String>,
    pub confirmado_en: Option<String>,
}

fn fila_compra(f: &rusqlite::Row) -> rusqlite::Result<FilaCompra> {
    Ok(FilaCompra {
        compra_id: f.get(0)?,
        proveedor_id: f.get(1)?,
        proveedor: f.get(2)?,
        doc_tipo: f.get(3)?,
        doc_numero: f.get(4)?,
        doc_autorizacion: f.get(5)?,
        doc_fecha: f.get(6)?,
        total_centavos: f.get(7)?,
        condicion: f.get(8)?,
        pagar_hasta: f.get(9)?,
        estado: f.get(10)?,
        observacion: f.get(11)?,
        confirmado_en: f.get(12)?,
    })
}

const SELECT_COMPRA: &str = "SELECT c.id, c.proveedor_id, pv.nombre, c.doc_tipo, c.doc_numero, c.doc_autorizacion, c.doc_fecha, c.total_documento_centavos,
                                    c.condicion, c.pagar_hasta, c.estado, c.observacion, c.confirmado_en
                             FROM compra c JOIN proveedor pv ON pv.id = c.proveedor_id";

pub fn listar(c: &Connection, estado: Option<&str>) -> Resultado<Vec<FilaCompra>> {
    let mut st = c.prepare(&format!("{SELECT_COMPRA} WHERE (?1 IS NULL OR c.estado = ?1) ORDER BY c.estado = 'BORRADOR' DESC, c.doc_fecha DESC, c.id DESC LIMIT 300"))?;
    let filas = st.query_map([estado], fila_compra)?.collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoteDeLinea {
    pub numero: String,
    pub vencimiento: Option<String>,
    pub ubicacion: String,
    pub cantidad_base: i64,
    pub costo_centavos: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaLinea {
    pub linea: i64,
    pub producto_id: i64,
    pub producto: String,
    pub unidad_base: String,
    pub presentacion_id: i64,
    pub presentacion: String,
    pub factor: i64,
    pub cantidad: i64,
    pub bonificacion: i64,
    pub cantidad_base: i64,
    pub costo_bruto_centavos: i64,
    pub descuento_centavos: i64,
    pub costo_neto_centavos: i64,
    pub costo_ref_centavos: Option<i64>,
    pub maneja_vencimiento: bool,
    pub cadena_frio: bool,
    pub temperatura_dc: Option<i64>,
    pub excepcion_motivo: Option<String>,
    pub lotes: Vec<LoteDeLinea>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetalleCompra {
    pub cabecera: FilaCompra,
    pub lineas: Vec<FilaLinea>,
}

pub fn detalle(c: &Connection, compra_id: i64) -> Resultado<DetalleCompra> {
    let cabecera = c
        .query_row(&format!("{SELECT_COMPRA} WHERE c.id = ?"), [compra_id], fila_compra)
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Compra no encontrada".into()))?;
    let mut st = c.prepare(
        "SELECT d.id, d.linea, d.producto_id, p.nombre_comercial, p.unidad_base, d.presentacion_id, pr.nombre, d.factor,
                d.cantidad_presentacion, d.bonificacion_presentacion, d.cantidad_base, d.costo_bruto_centavos, d.descuento_centavos,
                d.costo_neto_centavos, d.costo_ref_centavos, p.maneja_vencimiento, d.excepcion_motivo, p.cadena_frio, d.temperatura_dc
         FROM compra_detalle d JOIN producto p ON p.id = d.producto_id JOIN presentacion pr ON pr.id = d.presentacion_id
         WHERE d.compra_id = ? ORDER BY d.linea",
    )?;
    let mut lotes = c.prepare(
        "SELECT l.numero, l.fecha_vencimiento, u.nombre, cdl.cantidad_base, cdl.costo_centavos
         FROM compra_detalle_lote cdl JOIN lote l ON l.id = cdl.lote_id JOIN ubicacion u ON u.id = cdl.ubicacion_id
         WHERE cdl.compra_detalle_id = ? ORDER BY l.fecha_vencimiento, l.numero",
    )?;
    let filas = st
        .query_map([compra_id], |f| {
            Ok((
                f.get::<_, i64>(0)?,
                FilaLinea {
                    linea: f.get(1)?,
                    producto_id: f.get(2)?,
                    producto: f.get(3)?,
                    unidad_base: f.get(4)?,
                    presentacion_id: f.get(5)?,
                    presentacion: f.get(6)?,
                    factor: f.get(7)?,
                    cantidad: f.get(8)?,
                    bonificacion: f.get(9)?,
                    cantidad_base: f.get(10)?,
                    costo_bruto_centavos: f.get(11)?,
                    descuento_centavos: f.get(12)?,
                    costo_neto_centavos: f.get(13)?,
                    costo_ref_centavos: f.get(14)?,
                    maneja_vencimiento: f.get::<_, i64>(15)? != 0,
                    excepcion_motivo: f.get(16)?,
                    cadena_frio: f.get::<_, i64>(17)? != 0,
                    temperatura_dc: f.get(18)?,
                    lotes: vec![],
                },
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut lineas = Vec::with_capacity(filas.len());
    for (id, mut l) in filas {
        l.lotes = lotes
            .query_map([id], |f| Ok(LoteDeLinea { numero: f.get(0)?, vencimiento: f.get(1)?, ubicacion: f.get(2)?, cantidad_base: f.get(3)?, costo_centavos: f.get(4)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        lineas.push(l);
    }
    Ok(DetalleCompra { cabecera, lineas })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::catalogo::{alta_producto, AltaProducto, NuevoProducto};
    use crate::aplicacion::{inicio, productos};

    const T0: &str = "2026-12-01 12:00:00"; // 2026-12-01 en Bolivia
    const T1: &str = "2026-12-02 12:00:00";

    fn base() -> Connection {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        c
    }

    fn proveedor(c: &mut Connection, nombre: &str) -> i64 {
        crear_proveedor(c, &DatosProveedor { nombre, nit: None, telefono: None, email: None }, 1, T0).unwrap()
    }

    /// Producto con su presentación base (factor 1) y una caja x10. Devuelve (producto, base, caja).
    fn producto(c: &mut Connection, codigo: &str, categoria: &str) -> (i64, i64, i64) {
        let p = alta_producto(
            c,
            &AltaProducto {
                producto: NuevoProducto { codigo_interno: codigo, nombre_comercial: codigo, tipo: "OTRO", categoria, es_antimicrobiano: false, unidad_base: "tableta", precio_base_centavos: 100 },
                codigo_barras: None,
                entrada: None,
            },
            1,
            T0,
        )
        .unwrap();
        let caja = productos::nueva_presentacion(c, p.producto_id, "Caja x10", 10, 1000, 1, T0).unwrap();
        (p.producto_id, p.presentacion_base_id, caja)
    }

    fn cab<'a>(prov: i64, numero: &'a str, total: i64) -> Cabecera<'a> {
        Cabecera { proveedor_id: prov, doc_tipo: "NOTA_ENTREGA", doc_numero: numero, doc_autorizacion: None, doc_fecha: "2026-12-01", total_documento_centavos: total,
                   descuento_global_centavos: 0, condicion: "CONTADO", pagar_hasta: None, observacion: None }
    }

    fn linea(pres: i64, cant: i64, bonif: i64, bruto: i64, desc: i64) -> LineaNueva {
        LineaNueva { presentacion_id: pres, cantidad: cant, bonificacion: bonif, costo_bruto_centavos: bruto, descuento_centavos: desc, temperatura_dc: None }
    }

    fn recibir<'a>(linea: i64, lotes: Vec<(&'a str, Option<&'a str>, i64)>) -> Recepcion<'a> {
        Recepcion { linea, ubicacion_id: 1, lotes: lotes.into_iter().map(|(n, v, q)| LoteRecibido { numero: n, vencimiento: v, cantidad_base: q }).collect() }
    }

    fn saldo(c: &Connection, producto: i64) -> i64 {
        c.query_row("SELECT coalesce(sum(e.cantidad),0) FROM existencia e JOIN lote l ON l.id = e.lote_id WHERE l.producto_id = ?", [producto], |f| f.get(0)).unwrap()
    }

    fn estado(c: &Connection, id: i64) -> String {
        c.query_row("SELECT estado FROM compra WHERE id = ?", [id], |f| f.get(0)).unwrap()
    }

    #[test]
    fn el_descuento_global_se_prorratea_en_las_lineas() {
        let mut c = base();
        let prov = proveedor(&mut c, "P1");
        let (_, a, _) = producto(&mut c, "A", "LIBRE");
        let (_, b, _) = producto(&mut c, "B", "LIBRE");
        // Líneas de 30,00 y 10,00 con 4,00 de descuento global: el documento dice 36,00.
        let cabecera = Cabecera { descuento_global_centavos: 400, ..cab(prov, "1", 3600) };
        assert!(guardar_borrador(&mut c, None, &Cabecera { total_documento_centavos: 4000, ..cabecera }, &[linea(a, 30, 0, 3000, 0), linea(b, 10, 0, 1000, 0)], 1, T1).is_err());
        let id = guardar_borrador(&mut c, None, &cabecera, &[linea(a, 30, 0, 3000, 0), linea(b, 10, 0, 1000, 0)], 1, T1).unwrap();
        let d = detalle(&c, id).unwrap();
        assert_eq!(d.lineas.iter().map(|l| l.descuento_centavos).collect::<Vec<_>>(), vec![300, 100]);
        confirmar(&mut c, id, &[recibir(1, vec![("L1", Some("2027-06-30"), 30)]), recibir(2, vec![("L2", Some("2027-06-30"), 10)])], None, 1, T1).unwrap();
        let costo: i64 = c.query_row("SELECT sum(costo_total_centavos) FROM movimiento_stock WHERE tipo = 'COMPRA'", [], |f| f.get(0)).unwrap();
        assert_eq!(costo, 3600);
        assert!(guardar_borrador(&mut c, None, &Cabecera { descuento_global_centavos: 5000, ..cab(prov, "2", 0) }, &[linea(a, 1, 0, 100, 0)], 1, T1).is_err());
    }

    #[test]
    fn la_cadena_de_frio_anota_temperatura_y_fuera_de_rango_va_a_cuarentena() {
        let mut c = base();
        let prov = proveedor(&mut c, "P1");
        let (p, base_p, _) = producto(&mut c, "INS", "LIBRE");
        c.execute("UPDATE producto SET cadena_frio = 1 WHERE id = ?", [p]).unwrap();
        assert!(guardar_borrador(&mut c, None, &cab(prov, "1", 1000), &[linea(base_p, 10, 0, 1000, 0)], 1, T1).is_err());
        // 9,5 °C: fuera del rango 2,0 a 8,0.
        let caliente = LineaNueva { temperatura_dc: Some(95), ..linea(base_p, 10, 0, 1000, 0) };
        let id = guardar_borrador(&mut c, None, &cab(prov, "1", 1000), &[caliente], 1, T1).unwrap();
        let e = confirmar(&mut c, id, &[recibir(1, vec![("F1", Some("2027-06-30"), 10)])], None, 1, T1).unwrap_err();
        assert!(e.to_string().contains("cuarentena"));
        let cuarentena = crate::aplicacion::ubicaciones::crear(&mut c, "Cuarentena", "CUARENTENA", false, 1, T1).unwrap();
        confirmar(&mut c, id, &[Recepcion { ubicacion_id: cuarentena, ..recibir(1, vec![("F1", Some("2027-06-30"), 10)]) }], None, 1, T1).unwrap();
        // Dentro del rango entra al mostrador.
        let fria = LineaNueva { temperatura_dc: Some(50), ..linea(base_p, 10, 0, 1000, 0) };
        let id2 = guardar_borrador(&mut c, None, &cab(prov, "2", 1000), &[fria], 1, T1).unwrap();
        confirmar(&mut c, id2, &[recibir(1, vec![("F2", Some("2027-06-30"), 10)])], None, 1, T1).unwrap();
        assert_eq!(saldo(&c, p), 20);
    }

    #[test]
    fn el_reparto_es_exacto() {
        assert_eq!(repartir(3000, &[20, 10]), vec![2000, 1000]);
        assert_eq!(repartir(1000, &[1, 1, 1]), vec![333, 333, 334]);
        assert_eq!(repartir(0, &[5, 5]), vec![0, 0]);
        assert_eq!(repartir(7, &[10]), vec![7]);
        for total in [1, 99, 12_345, 1_000_001] {
            assert_eq!(repartir(total, &[3, 7, 11, 2]).iter().sum::<i64>(), total);
        }
    }

    #[test]
    fn proveedores_sin_duplicados_y_con_mensajes_claros() {
        let mut c = base();
        let a = crear_proveedor(&mut c, &DatosProveedor { nombre: "Droguería Sur", nit: Some("123"), telefono: None, email: None }, 1, T0).unwrap();
        assert!(crear_proveedor(&mut c, &DatosProveedor { nombre: "droguería sur", nit: None, telefono: None, email: None }, 1, T0).unwrap_err().to_string().len() > 0);
        let e = crear_proveedor(&mut c, &DatosProveedor { nombre: "Otra", nit: Some("123"), telefono: None, email: None }, 1, T0).unwrap_err();
        assert!(format!("{e:?}").contains("Droguería Sur"));
        assert!(crear_proveedor(&mut c, &DatosProveedor { nombre: "  ", nit: None, telefono: None, email: None }, 1, T0).is_err());
        editar_proveedor(&mut c, a, &DatosProveedor { nombre: "Droguería Sur SRL", nit: Some("123"), telefono: Some("2-111"), email: None }, 1, T0).unwrap();
        cambiar_activo_proveedor(&mut c, a, false, 1, T0).unwrap();
        assert!(listar_proveedores(&c, false).unwrap().is_empty());
        assert_eq!(listar_proveedores(&c, true).unwrap()[0].nombre, "Droguería Sur SRL");
    }

    #[test]
    fn el_borrador_se_valida_y_se_puede_reemplazar() {
        let mut c = base();
        let prov = proveedor(&mut c, "P1");
        let (_, base_pres, caja) = producto(&mut c, "A", "LIBRE");
        let ls = [linea(caja, 2, 0, 2000, 0)];
        // total que no coincide, factura sin autorización, fecha futura, crédito sin fecha de pago, sin líneas
        assert!(guardar_borrador(&mut c, None, &cab(prov, "1", 999), &ls, 1, T1).is_err());
        let mut factura = cab(prov, "1", 2000);
        factura.doc_tipo = "FACTURA";
        assert!(guardar_borrador(&mut c, None, &factura, &ls, 1, T1).is_err());
        let mut futura = cab(prov, "1", 2000);
        futura.doc_fecha = "2026-12-25";
        assert!(guardar_borrador(&mut c, None, &futura, &ls, 1, T1).is_err());
        let mut credito = cab(prov, "1", 2000);
        credito.condicion = "CREDITO";
        assert!(guardar_borrador(&mut c, None, &credito, &ls, 1, T1).is_err());
        assert!(guardar_borrador(&mut c, None, &cab(prov, "1", 0), &[], 1, T1).is_err());
        let n: i64 = c.query_row("SELECT count(*) FROM compra", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 0);
        // Guardar y luego reemplazar las líneas del mismo borrador.
        let id = guardar_borrador(&mut c, None, &cab(prov, "1", 2000), &ls, 1, T1).unwrap();
        guardar_borrador(&mut c, Some(id), &cab(prov, "1", 1700), &[linea(base_pres, 20, 0, 2000, 300)], 1, T1).unwrap();
        let d = detalle(&c, id).unwrap();
        assert_eq!((d.lineas.len(), d.lineas[0].cantidad_base, d.cabecera.total_centavos), (1, 20, 1700));
        // El mismo documento del mismo proveedor no se repite; con otro número sí.
        assert!(guardar_borrador(&mut c, None, &cab(prov, "1", 2000), &ls, 1, T1).is_err());
        guardar_borrador(&mut c, None, &cab(prov, "2", 2000), &ls, 1, T1).unwrap();
    }

    #[test]
    fn no_se_compran_controlados_ni_presentaciones_ajenas() {
        let mut c = base();
        let prov = proveedor(&mut c, "P1");
        let (_, _, psi) = producto(&mut c, "PSI", "PSICOTROPICO");
        let e = guardar_borrador(&mut c, None, &cab(prov, "1", 1000), &[linea(psi, 1, 0, 1000, 0)], 1, T1).unwrap_err();
        assert!(matches!(e, ErrorApp::NoSoportado(_)));
        assert!(matches!(guardar_borrador(&mut c, None, &cab(prov, "1", 1000), &[linea(9999, 1, 0, 1000, 0)], 1, T1).unwrap_err(), ErrorApp::NoEncontrado(_)));
    }

    #[test]
    fn confirmar_recibe_por_lotes_con_costo_exacto_y_actualiza_el_ultimo_costo() {
        let mut c = base();
        let prov = proveedor(&mut c, "P1");
        let (p, _, caja) = producto(&mut c, "A", "LIBRE");
        // 2 cajas compradas + 1 bonificada = 30 tabletas por Bs 30,00 (3000 centavos).
        let id = guardar_borrador(&mut c, None, &cab(prov, "1", 3000), &[linea(caja, 2, 1, 3000, 0)], 1, T1).unwrap();
        confirmar(&mut c, id, &[recibir(1, vec![("L1", Some("2027-06-30"), 20), ("L2", Some("2027-09-30"), 10)])], None, 1, T1).unwrap();
        assert_eq!(estado(&c, id), "CONFIRMADA");
        assert_eq!(saldo(&c, p), 30);
        let d = detalle(&c, id).unwrap();
        let costos: Vec<i64> = d.lineas[0].lotes.iter().map(|l| l.costo_centavos).collect();
        assert_eq!(costos, vec![2000, 1000]);
        // Último costo por caja: 3000 / 3 cajas (compradas + bonificadas) = 1000.
        let ult: i64 = c.query_row("SELECT ultimo_costo_centavos FROM producto_proveedor WHERE producto_id = ? AND proveedor_id = ?", params![p, prov], |f| f.get(0)).unwrap();
        assert_eq!(ult, 1000);
        // Ya no se edita, ni se cancela, ni se confirma otra vez.
        assert!(guardar_borrador(&mut c, Some(id), &cab(prov, "1", 3000), &[linea(caja, 2, 1, 3000, 0)], 1, T1).is_err());
        assert!(cancelar(&mut c, id, 1, T1).is_err());
        assert!(confirmar(&mut c, id, &[recibir(1, vec![("L1", Some("2027-06-30"), 30)])], None, 1, T1).is_err());
        assert_eq!(saldo(&c, p), 30);
        let n: i64 = c.query_row("SELECT count(*) FROM auditoria WHERE accion = 'COMPRA_CONFIRMADA'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn una_recepcion_invalida_no_deja_nada_a_medias() {
        let mut c = base();
        let prov = proveedor(&mut c, "P1");
        let (p, _, caja) = producto(&mut c, "A", "LIBRE");
        let id = guardar_borrador(&mut c, None, &cab(prov, "1", 2000), &[linea(caja, 2, 0, 2000, 0)], 1, T1).unwrap();
        let malas: Vec<(&str, Vec<Recepcion>)> = vec![
            ("lotes que no suman", vec![recibir(1, vec![("L1", Some("2027-06-30"), 19)])]),
            ("falta la línea", vec![]),
            ("lote vencido", vec![recibir(1, vec![("L1", Some("2026-11-30"), 20)])]),
            ("sin vencimiento", vec![recibir(1, vec![("L1", None, 20)])]),
            ("fecha inválida", vec![recibir(1, vec![("L1", Some("2027-13-45"), 20)])]),
            ("lote repetido", vec![recibir(1, vec![("L1", Some("2027-06-30"), 10), ("l1", Some("2027-06-30"), 10)])]),
            ("cantidad cero", vec![recibir(1, vec![("L1", Some("2027-06-30"), 20), ("L2", Some("2027-06-30"), 0)])]),
            ("ubicación inexistente", vec![Recepcion { linea: 1, ubicacion_id: 99, lotes: vec![LoteRecibido { numero: "L1", vencimiento: Some("2027-06-30"), cantidad_base: 20 }] }]),
        ];
        for (caso, r) in malas {
            assert!(confirmar(&mut c, id, &r, None, 1, T1).is_err(), "{caso} debía fallar");
            assert_eq!(estado(&c, id), "BORRADOR", "{caso}");
            assert_eq!(saldo(&c, p), 0, "{caso}");
        }
        let lotes: i64 = c.query_row("SELECT count(*) FROM lote", [], |f| f.get(0)).unwrap();
        assert_eq!(lotes, 0);
        confirmar(&mut c, id, &[recibir(1, vec![("L1", Some("2027-06-30"), 20)])], None, 1, T1).unwrap();
        assert_eq!(saldo(&c, p), 20);
    }

    #[test]
    fn reutiliza_el_lote_del_mismo_vencimiento_y_frena_los_dudosos() {
        let mut c = base();
        let prov = proveedor(&mut c, "P1");
        let (p, _, caja) = producto(&mut c, "A", "LIBRE");
        let c1 = guardar_borrador(&mut c, None, &cab(prov, "1", 1000), &[linea(caja, 1, 0, 1000, 0)], 1, T1).unwrap();
        confirmar(&mut c, c1, &[recibir(1, vec![("L1", Some("2027-06-30"), 10)])], None, 1, T1).unwrap();
        let c2 = guardar_borrador(&mut c, None, &cab(prov, "2", 1000), &[linea(caja, 1, 0, 1000, 0)], 1, T1).unwrap();
        // Mismo número con otro vencimiento: se detiene.
        assert!(confirmar(&mut c, c2, &[recibir(1, vec![("L1", Some("2028-01-31"), 10)])], None, 1, T1).is_err());
        // Mismo número y vencimiento: suma al lote existente.
        confirmar(&mut c, c2, &[recibir(1, vec![("L1", Some("2027-06-30"), 10)])], None, 1, T1).unwrap();
        assert_eq!(saldo(&c, p), 20);
        let n: i64 = c.query_row("SELECT count(*) FROM lote WHERE producto_id = ?", [p], |f| f.get(0)).unwrap();
        assert_eq!(n, 1);
        // Un lote en cuarentena no recibe más mercadería hasta resolverlo.
        c.execute("UPDATE lote SET estado = 'CUARENTENA'", []).unwrap();
        let c3 = guardar_borrador(&mut c, None, &cab(prov, "3", 1000), &[linea(caja, 1, 0, 1000, 0)], 1, T1).unwrap();
        assert!(confirmar(&mut c, c3, &[recibir(1, vec![("L1", Some("2027-06-30"), 10)])], None, 1, T1).is_err());
    }

    #[test]
    fn el_salto_de_costo_y_la_vida_util_piden_excepcion_con_motivo() {
        let mut c = base();
        let prov = proveedor(&mut c, "P1");
        let (_, _, caja) = producto(&mut c, "A", "LIBRE");
        let c1 = guardar_borrador(&mut c, None, &cab(prov, "1", 1000), &[linea(caja, 1, 0, 1000, 0)], 1, T1).unwrap();
        confirmar(&mut c, c1, &[recibir(1, vec![("L1", Some("2027-06-30"), 10)])], None, 1, T1).unwrap(); // sin costo anterior: pasa
        // +50 % frente a Bs 10,00 por caja (tolerancia 20 %).
        let c2 = guardar_borrador(&mut c, None, &cab(prov, "2", 1500), &[linea(caja, 1, 0, 1500, 0)], 1, T1).unwrap();
        let r = [recibir(1, vec![("L2", Some("2027-06-30"), 10)])];
        let e = confirmar(&mut c, c2, &r, None, 1, T1).unwrap_err();
        assert!(format!("{e:?}").contains("excepción"));
        assert!(confirmar(&mut c, c2, &r, Some("   "), 1, T1).is_err()); // el motivo en blanco no vale
        assert_eq!(estado(&c, c2), "BORRADOR");
        confirmar(&mut c, c2, &r, Some("Subió el dólar, confirmado por teléfono"), 1, T1).unwrap();
        let motivo: String = c.query_row("SELECT excepcion_motivo FROM compra_detalle WHERE compra_id = ?", [c2], |f| f.get(0)).unwrap();
        assert!(motivo.contains("dólar"));
        // Vida útil mínima de 90 días: un lote que vence en 30 días necesita excepción.
        c.execute("UPDATE config_compra SET vida_util_minima_dias = 90, modificado_por = 1, modificado_en = ?", [T1]).unwrap();
        let c3 = guardar_borrador(&mut c, None, &cab(prov, "3", 1500), &[linea(caja, 1, 0, 1500, 0)], 1, T1).unwrap();
        let corto = [recibir(1, vec![("L3", Some("2027-01-02"), 10)])];
        assert!(confirmar(&mut c, c3, &corto, None, 1, T1).is_err());
        confirmar(&mut c, c3, &corto, Some("Lote corto aceptado por el regente"), 1, T1).unwrap();
    }

    #[test]
    fn cancelar_un_borrador_libera_su_documento() {
        let mut c = base();
        let prov = proveedor(&mut c, "P1");
        let (_, _, caja) = producto(&mut c, "A", "LIBRE");
        let id = guardar_borrador(&mut c, None, &cab(prov, "7", 1000), &[linea(caja, 1, 0, 1000, 0)], 1, T1).unwrap();
        cancelar(&mut c, id, 1, T1).unwrap();
        assert_eq!(estado(&c, id), "CANCELADA");
        assert!(guardar_borrador(&mut c, Some(id), &cab(prov, "7", 1000), &[linea(caja, 1, 0, 1000, 0)], 1, T1).is_err());
        guardar_borrador(&mut c, None, &cab(prov, "7", 1000), &[linea(caja, 1, 0, 1000, 0)], 1, T1).unwrap();
        assert_eq!(listar(&c, Some("BORRADOR")).unwrap().len(), 1);
        assert_eq!(listar(&c, None).unwrap().len(), 2);
    }
}
