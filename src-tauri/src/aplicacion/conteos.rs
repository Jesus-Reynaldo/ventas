//! Conteo físico por ubicación (`008_conteo_fisico.md`). Al cerrar, cada diferencia entre lo contado y el
//! saldo de ese momento se registra como un `AJUSTE` que apunta al conteo; el conteo cerrado es el acta.

use super::auditoria::{self, Evento};
use super::devoluciones::UBICACION_DEVOLUCIONES;
use super::{escritura, requerir_texto};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaConteo {
    pub conteo_id: i64,
    pub ubicacion: String,
    pub estado: String,
    pub creado_por: String,
    pub creado_en: String,
    pub cerrado_en: Option<String>,
    pub observacion: Option<String>,
    pub lineas: i64,
    pub contadas: i64,
    /// Suma de las diferencias de las líneas con ajuste (solo en un conteo cerrado).
    pub diferencia_neta: i64,
}

pub fn listar(c: &Connection) -> Resultado<Vec<FilaConteo>> {
    let mut st = c.prepare(
        "SELECT k.id, u.nombre, k.estado, us.nombre, k.creado_en, k.cerrado_en, k.observacion,
                (SELECT count(*) FROM conteo_linea WHERE conteo_id = k.id),
                (SELECT count(*) FROM conteo_linea WHERE conteo_id = k.id AND contado IS NOT NULL),
                coalesce((SELECT sum(contado - sistema_al_cerrar) FROM conteo_linea WHERE conteo_id = k.id AND sistema_al_cerrar IS NOT NULL), 0)
         FROM conteo k JOIN ubicacion u ON u.id = k.ubicacion_id JOIN usuario us ON us.id = k.creado_por
         ORDER BY k.estado <> 'ABIERTO', k.id DESC LIMIT 100",
    )?;
    let filas = st
        .query_map([], |f| {
            Ok(FilaConteo {
                conteo_id: f.get(0)?,
                ubicacion: f.get(1)?,
                estado: f.get(2)?,
                creado_por: f.get(3)?,
                creado_en: f.get(4)?,
                cerrado_en: f.get(5)?,
                observacion: f.get(6)?,
                lineas: f.get(7)?,
                contadas: f.get(8)?,
                diferencia_neta: f.get(9)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaConteo {
    pub lote_id: i64,
    pub producto: String,
    pub unidad_base: String,
    pub numero: String,
    pub vencimiento: Option<String>,
    /// Saldo actual mientras está abierto; el saldo al cerrar cuando está cerrado.
    pub sistema: i64,
    pub contado: Option<i64>,
    pub ajustado: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetalleConteo {
    pub conteo: FilaConteo,
    pub lineas: Vec<LineaConteo>,
}

pub fn detalle(c: &Connection, conteo_id: i64) -> Resultado<DetalleConteo> {
    let conteo = listar(c)?
        .into_iter()
        .find(|k| k.conteo_id == conteo_id)
        .ok_or_else(|| ErrorApp::NoEncontrado("Conteo no encontrado".into()))?;
    let mut st = c.prepare(
        "SELECT l.lote_id, p.nombre_comercial, p.unidad_base, lo.numero, lo.fecha_vencimiento,
                coalesce(l.sistema_al_cerrar, (SELECT e.cantidad FROM existencia e WHERE e.lote_id = l.lote_id AND e.ubicacion_id = k.ubicacion_id), 0),
                l.contado, l.movimiento_stock_id IS NOT NULL
         FROM conteo_linea l JOIN conteo k ON k.id = l.conteo_id JOIN lote lo ON lo.id = l.lote_id JOIN producto p ON p.id = lo.producto_id
         WHERE l.conteo_id = ? ORDER BY p.nombre_comercial COLLATE NOCASE, lo.fecha_vencimiento, lo.numero",
    )?;
    let lineas = st
        .query_map([conteo_id], |f| {
            Ok(LineaConteo {
                lote_id: f.get(0)?,
                producto: f.get(1)?,
                unidad_base: f.get(2)?,
                numero: f.get(3)?,
                vencimiento: f.get(4)?,
                sistema: f.get(5)?,
                contado: f.get(6)?,
                ajustado: f.get::<_, i64>(7)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(DetalleConteo { conteo, lineas })
}

/// Abre un conteo con los lotes que tienen saldo en la ubicación (sin anulados ni controlados).
pub fn abrir(c: &mut Connection, ubicacion_id: i64, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    let tx = escritura(c)?;
    let (nombre, activo): (String, i64) = tx
        .query_row("SELECT nombre, activo FROM ubicacion WHERE id = ?", [ubicacion_id], |f| Ok((f.get(0)?, f.get(1)?)))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Ubicación no encontrada".into()))?;
    if activo == 0 {
        return Err(ErrorApp::Validacion("La ubicación está inactiva".into()));
    }
    if nombre == UBICACION_DEVOLUCIONES {
        return Err(ErrorApp::Validacion("Lo que está en Devoluciones se resuelve desde la revisión de devoluciones".into()));
    }
    let abierto: Option<i64> = tx.query_row("SELECT id FROM conteo WHERE ubicacion_id = ? AND estado = 'ABIERTO'", [ubicacion_id], |f| f.get(0)).optional()?;
    if abierto.is_some() {
        return Err(ErrorApp::Validacion(format!("Ya hay un conteo abierto en «{nombre}»: termínelo o cancélelo")));
    }
    tx.execute("INSERT INTO conteo(ubicacion_id, creado_por, creado_en) VALUES (?,?,?)", params![ubicacion_id, usuario_id, ahora])?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO conteo_linea(conteo_id, lote_id)
         SELECT ?1, e.lote_id FROM existencia e JOIN lote l ON l.id = e.lote_id JOIN producto p ON p.id = l.producto_id
         JOIN categoria_control cc ON cc.id = p.categoria_control_id
         WHERE e.ubicacion_id = ?2 AND e.cantidad > 0 AND l.estado <> 'ANULADO' AND cc.requiere_libro = 0",
        params![id, ubicacion_id],
    )?;
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "CONTEO_ABIERTO").entidad("conteo", id).detalle(json!({ "ubicacion": nombre })), ahora)?;
    tx.commit()?;
    Ok(id)
}

fn exigir_abierto(c: &Connection, conteo_id: i64) -> Resultado<()> {
    let estado: String = c
        .query_row("SELECT estado FROM conteo WHERE id = ?", [conteo_id], |f| f.get(0))
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Conteo no encontrado".into()))?;
    if estado != "ABIERTO" {
        return Err(ErrorApp::Validacion("El conteo ya no está abierto".into()));
    }
    Ok(())
}

/// Anota lo contado de un lote. Si el lote no estaba en la lista (está en el estante pero el sistema no lo
/// tiene en esa ubicación), lo agrega. `None` lo deja sin contar.
pub fn anotar(c: &mut Connection, conteo_id: i64, lote_id: i64, contado: Option<i64>) -> Resultado<()> {
    if contado.is_some_and(|n| n < 0) {
        return Err(ErrorApp::Validacion("Lo contado no puede ser negativo".into()));
    }
    let tx = escritura(c)?;
    exigir_abierto(&tx, conteo_id)?;
    let fila: (String, i64) = tx
        .query_row(
            "SELECT l.estado, cc.requiere_libro FROM lote l JOIN producto p ON p.id = l.producto_id JOIN categoria_control cc ON cc.id = p.categoria_control_id WHERE l.id = ?",
            [lote_id],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Lote no encontrado".into()))?;
    if fila.0 == "ANULADO" {
        return Err(ErrorApp::Validacion("Un lote anulado no se cuenta".into()));
    }
    if fila.1 != 0 {
        return Err(ErrorApp::NoSoportado("Los productos con libro de control no entran en el conteo".into()));
    }
    tx.execute(
        "INSERT INTO conteo_linea(conteo_id, lote_id, contado) VALUES (?1, ?2, ?3) ON CONFLICT(conteo_id, lote_id) DO UPDATE SET contado = excluded.contado",
        params![conteo_id, lote_id, contado],
    )?;
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CierreConteo {
    pub ajustes: i64,
    pub sobrante: i64,
    pub faltante: i64,
}

fn texto_problema(p: &str) -> &str {
    match p {
        "LINEA_SIN_CONTAR" => "hay lotes sin contar",
        "DIFERENCIA_SIN_AJUSTE" => "una diferencia quedó sin ajuste",
        "SALDO_NO_COINCIDE_CON_LO_CONTADO" => "el saldo no quedó igual a lo contado",
        otro => otro,
    }
}

/// Cierra el conteo: compara con el saldo de este momento y ajusta cada diferencia.
pub fn cerrar(c: &mut Connection, conteo_id: i64, motivo: &str, usuario_id: i64, ahora: &str) -> Resultado<CierreConteo> {
    requerir_texto(motivo, "El motivo")?;
    let tx = escritura(c)?;
    exigir_abierto(&tx, conteo_id)?;
    let ubicacion: i64 = tx.query_row("SELECT ubicacion_id FROM conteo WHERE id = ?", [conteo_id], |f| f.get(0))?;
    let lineas: Vec<(i64, Option<i64>, i64)> = tx
        .prepare(
            "SELECT l.lote_id, l.contado, coalesce((SELECT e.cantidad FROM existencia e WHERE e.lote_id = l.lote_id AND e.ubicacion_id = ?2), 0)
             FROM conteo_linea l WHERE l.conteo_id = ?1",
        )?
        .query_map(params![conteo_id, ubicacion], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    if lineas.is_empty() {
        return Err(ErrorApp::Validacion("El conteo no tiene lotes: agréguelos o cancélelo".into()));
    }
    let sin_contar = lineas.iter().filter(|l| l.1.is_none()).count();
    if sin_contar > 0 {
        return Err(ErrorApp::Validacion(format!("Faltan {sin_contar} lote(s) por contar: anote 0 si no hay ninguno")));
    }
    let texto = format!("Conteo físico N.º {conteo_id}: {}", motivo.trim());
    let mut r = CierreConteo { ajustes: 0, sobrante: 0, faltante: 0 };
    for (lote, contado, sistema) in lineas {
        let contado = contado.expect("validado arriba");
        tx.execute("UPDATE conteo_linea SET sistema_al_cerrar = ? WHERE conteo_id = ? AND lote_id = ?", params![sistema, conteo_id, lote])?;
        let diferencia = contado - sistema;
        if diferencia == 0 {
            continue;
        }
        tx.execute(
            "INSERT INTO movimiento_stock(lote_id, ubicacion_id, tipo, cantidad, motivo, referencia_tipo, referencia_id, clave_operacion, usuario_id, fecha_hora)
             VALUES (?,?,'AJUSTE',?,?,'CONTEO',?,?,?,?)",
            params![lote, ubicacion, diferencia, texto, conteo_id, format!("conteo-{conteo_id}-{lote}"), usuario_id, ahora],
        )?;
        let mov = tx.last_insert_rowid();
        tx.execute("UPDATE conteo_linea SET movimiento_stock_id = ? WHERE conteo_id = ? AND lote_id = ?", params![mov, conteo_id, lote])?;
        r.ajustes += 1;
        if diferencia > 0 {
            r.sobrante += diferencia;
        } else {
            r.faltante -= diferencia;
        }
    }
    tx.execute(
        "UPDATE conteo SET estado = 'CERRADO', cerrado_por = ?, cerrado_en = ?, observacion = ? WHERE id = ?",
        params![usuario_id, ahora, motivo.trim(), conteo_id],
    )?;
    let mut st = tx.prepare("SELECT problema FROM v_conteo_descuadre WHERE conteo_id = ?")?;
    let problemas = st.query_map([conteo_id], |f| f.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    drop(st);
    if !problemas.is_empty() {
        let legible: Vec<&str> = problemas.iter().map(|p| texto_problema(p)).collect();
        return Err(ErrorApp::Validacion(format!("El conteo no pasó la verificación: {}", legible.join("; "))));
    }
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "CONTEO_CERRADO").entidad("conteo", conteo_id).detalle(json!({ "ajustes": r.ajustes, "sobrante": r.sobrante, "faltante": r.faltante })),
        ahora,
    )?;
    tx.commit()?;
    Ok(r)
}

pub fn cancelar(c: &mut Connection, conteo_id: i64, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    exigir_abierto(&tx, conteo_id)?;
    tx.execute("UPDATE conteo SET estado = 'CANCELADO', cerrado_en = ? WHERE id = ?", params![ahora, conteo_id])?;
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "CONTEO_CANCELADO").entidad("conteo", conteo_id), ahora)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::catalogo::{alta_producto, AltaProducto, EntradaStock, NuevoProducto};
    use crate::aplicacion::{inicio, stock};

    const T0: &str = "2026-12-02 12:00:00";
    const T1: &str = "2026-12-02 13:00:00";

    fn base() -> Connection {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        c
    }

    fn lote(c: &mut Connection, codigo: &str, categoria: &str, cantidad: i64) -> i64 {
        let p = alta_producto(
            c,
            &AltaProducto {
                producto: NuevoProducto { codigo_interno: codigo, nombre_comercial: codigo, tipo: "OTRO", categoria, es_antimicrobiano: false, unidad_base: "u", precio_base_centavos: 100 },
                codigo_barras: None,
                entrada: Some(EntradaStock { producto_id: 0, numero_lote: "L1", vencimiento: Some("2027-12-31"), ubicacion_id: 1, cantidad_base: cantidad, tipo: "SALDO_INICIAL", clave_operacion: &format!("ini-{codigo}") }),
            },
            1,
            T0,
        )
        .unwrap();
        c.query_row("SELECT id FROM lote WHERE producto_id = ?", [p.producto_id], |f| f.get(0)).unwrap()
    }

    fn saldo(c: &Connection, lote: i64) -> i64 {
        c.query_row("SELECT coalesce(sum(cantidad),0) FROM existencia WHERE lote_id = ? AND ubicacion_id = 1", [lote], |f| f.get(0)).unwrap()
    }

    #[test]
    fn cierra_con_sobrantes_y_faltantes_contra_el_saldo_del_cierre() {
        let mut c = base();
        let a = lote(&mut c, "A", "LIBRE", 10);
        let b = lote(&mut c, "B", "LIBRE", 5);
        lote(&mut c, "C", "PSICOTROPICO", 3); // no entra
        let k = abrir(&mut c, 1, 1, T0).unwrap();
        assert!(abrir(&mut c, 1, 1, T0).is_err()); // uno abierto por ubicación
        assert_eq!(detalle(&c, k).unwrap().lineas.len(), 2);
        anotar(&mut c, k, a, Some(8)).unwrap();
        assert!(cerrar(&mut c, k, "Inventario mensual", 1, T1).is_err()); // falta contar B
        anotar(&mut c, k, b, Some(7)).unwrap();
        // Mientras tanto se da de baja 1 de A: al cerrar, el saldo es 9 y lo contado 8.
        stock::ajustar(&mut c, &stock::Ajuste { lote_id: a, ubicacion_id: 1, tipo: "BAJA_DANO", cantidad: 1, motivo: Some("Se rompió"), clave_operacion: "b1" }, 1, T0).unwrap();
        let r = cerrar(&mut c, k, "Inventario mensual", 1, T1).unwrap();
        assert_eq!(r, CierreConteo { ajustes: 2, sobrante: 2, faltante: 1 });
        assert_eq!((saldo(&c, a), saldo(&c, b)), (8, 7));
        let d = detalle(&c, k).unwrap();
        assert_eq!((d.conteo.estado.as_str(), d.conteo.diferencia_neta), ("CERRADO", 1));
        assert!(d.lineas.iter().all(|l| l.ajustado));
        // Cerrado no cambia.
        assert!(anotar(&mut c, k, a, Some(1)).is_err());
        assert!(cancelar(&mut c, k, 1, T1).is_err());
        let motivo: String = c.query_row("SELECT motivo FROM movimiento_stock WHERE referencia_tipo = 'CONTEO' LIMIT 1", [], |f| f.get(0)).unwrap();
        assert!(motivo.starts_with(&format!("Conteo físico N.º {k}")));
    }

    #[test]
    fn agrega_lotes_encontrados_y_cancela_sin_tocar_el_stock() {
        let mut c = base();
        let a = lote(&mut c, "A", "LIBRE", 10);
        let bodega = crate::aplicacion::ubicaciones::crear(&mut c, "Bodega", "GENERAL", false, 1, T0).unwrap();
        let k = abrir(&mut c, bodega, 1, T0).unwrap();
        assert!(detalle(&c, k).unwrap().lineas.is_empty());
        anotar(&mut c, k, a, Some(2)).unwrap(); // estaba en la bodega sin registrar
        assert_eq!(detalle(&c, k).unwrap().lineas[0].sistema, 0);
        cancelar(&mut c, k, 1, T1).unwrap();
        assert_eq!(saldo(&c, a), 10);
        // Ya cancelado, se puede abrir otro y cerrarlo con el lote encontrado.
        let k2 = abrir(&mut c, bodega, 1, T1).unwrap();
        anotar(&mut c, k2, a, Some(2)).unwrap();
        cerrar(&mut c, k2, "Revisión", 1, T1).unwrap();
        let en_bodega: i64 = c.query_row("SELECT cantidad FROM existencia WHERE lote_id = ? AND ubicacion_id = ?", [a, bodega], |f| f.get(0)).unwrap();
        assert_eq!(en_bodega, 2);
        assert!(anotar(&mut c, k2, a, Some(-1)).is_err());
    }
}
