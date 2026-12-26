//! Promociones de Fase 1 (`PORCENTAJE`, `MONTO_FIJO`, `VENCIMIENTO_LOTE`) y topes de descuento manual por
//! rol (`002_promociones_fidelidad.md`). Los tipos de Fase 2 (`NXM`, `COMBO`) existen en el esquema pero
//! no se crean desde aquí. Una promoción usada no cambia sus condiciones (lo impide la base): se desactiva.

use super::auditoria::{self, Evento};
use super::{escritura, requerir_texto};
use crate::dominio::descuentos::{Beneficio, PromoAplicable};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Alcance {
    /// `PRODUCTO`, `PRESENTACION`, `LABORATORIO`, `CATEGORIA` o `LOTE`.
    pub tipo: String,
    pub id: i64,
    /// Solo al listar: el nombre de lo alcanzado.
    #[serde(default)]
    pub descripcion: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaPromocion {
    pub promocion_id: i64,
    pub nombre: String,
    pub tipo: String,
    pub porcentaje_pb: Option<i64>,
    pub monto_centavos: Option<i64>,
    pub cantidad_minima: i64,
    pub solo_clientes: bool,
    pub vigente_desde: String,
    pub vigente_hasta: Option<String>,
    pub activo: bool,
    /// Ya se aplicó en alguna venta: sus condiciones no se pueden cambiar.
    pub usada: bool,
    pub alcances: Vec<Alcance>,
}

const COLUMNA: [(&str, &str); 5] = [
    ("PRODUCTO", "producto_id"),
    ("PRESENTACION", "presentacion_id"),
    ("LABORATORIO", "laboratorio_id"),
    ("CATEGORIA", "categoria_control_id"),
    ("LOTE", "lote_id"),
];

pub fn listar(c: &Connection, incluir_inactivas: bool) -> Resultado<Vec<FilaPromocion>> {
    let mut st = c.prepare(
        "SELECT p.id, p.nombre, p.tipo, p.porcentaje_pb, p.monto_centavos, p.cantidad_minima, p.solo_clientes, p.vigente_desde, p.vigente_hasta,
                p.activo, EXISTS (SELECT 1 FROM descuento_aplicado WHERE promocion_id = p.id)
         FROM promocion p WHERE (?1 = 1 OR p.activo = 1) AND p.tipo IN ('PORCENTAJE','MONTO_FIJO','VENCIMIENTO_LOTE')
         ORDER BY p.activo DESC, p.vigente_desde DESC, p.id DESC",
    )?;
    let mut filas = st
        .query_map([incluir_inactivas as i64], |f| {
            Ok(FilaPromocion {
                promocion_id: f.get(0)?,
                nombre: f.get(1)?,
                tipo: f.get(2)?,
                porcentaje_pb: f.get(3)?,
                monto_centavos: f.get(4)?,
                cantidad_minima: f.get(5)?,
                solo_clientes: f.get::<_, i64>(6)? != 0,
                vigente_desde: f.get(7)?,
                vigente_hasta: f.get(8)?,
                activo: f.get::<_, i64>(9)? != 0,
                usada: f.get::<_, i64>(10)? != 0,
                alcances: vec![],
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut al = c.prepare(
        "SELECT CASE WHEN a.producto_id IS NOT NULL THEN 'PRODUCTO' WHEN a.presentacion_id IS NOT NULL THEN 'PRESENTACION'
                     WHEN a.laboratorio_id IS NOT NULL THEN 'LABORATORIO' WHEN a.categoria_control_id IS NOT NULL THEN 'CATEGORIA' ELSE 'LOTE' END,
                coalesce(a.producto_id, a.presentacion_id, a.laboratorio_id, a.categoria_control_id, a.lote_id),
                coalesce(p.nombre_comercial, pp.nombre_comercial || ' · ' || pr.nombre, lab.nombre, cc.nombre, lp.nombre_comercial || ' · lote ' || l.numero, '')
         FROM promocion_alcance a
         LEFT JOIN producto p ON p.id = a.producto_id
         LEFT JOIN presentacion pr ON pr.id = a.presentacion_id LEFT JOIN producto pp ON pp.id = pr.producto_id
         LEFT JOIN laboratorio lab ON lab.id = a.laboratorio_id
         LEFT JOIN categoria_control cc ON cc.id = a.categoria_control_id
         LEFT JOIN lote l ON l.id = a.lote_id LEFT JOIN producto lp ON lp.id = l.producto_id
         WHERE a.promocion_id = ? ORDER BY a.id",
    )?;
    for f in &mut filas {
        f.alcances = al
            .query_map([f.promocion_id], |r| Ok(Alcance { tipo: r.get(0)?, id: r.get(1)?, descripcion: r.get(2)? }))?
            .collect::<Result<Vec<_>, _>>()?;
    }
    Ok(filas)
}

pub struct NuevaPromocion<'a> {
    pub nombre: &'a str,
    pub tipo: &'a str,
    pub porcentaje_pb: Option<i64>,
    pub monto_centavos: Option<i64>,
    pub cantidad_minima: i64,
    pub solo_clientes: bool,
    pub vigente_desde: &'a str,
    pub vigente_hasta: Option<&'a str>,
    pub alcances: &'a [Alcance],
}

pub fn crear(c: &mut Connection, p: &NuevaPromocion, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    requerir_texto(p.nombre, "El nombre de la promoción")?;
    if !matches!(p.tipo, "PORCENTAJE" | "MONTO_FIJO" | "VENCIMIENTO_LOTE") {
        return Err(ErrorApp::Validacion("Por ahora solo hay promociones por porcentaje, monto fijo o vencimiento de lote".into()));
    }
    match (p.tipo, p.porcentaje_pb, p.monto_centavos) {
        ("PORCENTAJE", Some(pb), None) | ("VENCIMIENTO_LOTE", Some(pb), None) if (1..=9999).contains(&pb) => {}
        ("MONTO_FIJO", None, Some(m)) | ("VENCIMIENTO_LOTE", None, Some(m)) if m > 0 => {}
        ("PORCENTAJE", _, _) => return Err(ErrorApp::Validacion("Indique un porcentaje entre 0,01 % y 99,99 %".into())),
        ("MONTO_FIJO", _, _) => return Err(ErrorApp::Validacion("Indique el monto de descuento por unidad de la presentación".into())),
        _ => return Err(ErrorApp::Validacion("Indique un porcentaje o un monto por unidad, no ambos".into())),
    }
    if p.cantidad_minima < 1 {
        return Err(ErrorApp::Validacion("La cantidad mínima es 1 o más".into()));
    }
    if p.alcances.is_empty() {
        return Err(ErrorApp::Validacion("Indique a qué se aplica la promoción".into()));
    }
    for a in p.alcances {
        if !COLUMNA.iter().any(|(t, _)| *t == a.tipo) {
            return Err(ErrorApp::Validacion("Alcance de promoción no válido".into()));
        }
        if p.tipo == "MONTO_FIJO" && a.tipo != "PRESENTACION" {
            return Err(ErrorApp::Validacion("Un monto fijo se aplica a presentaciones concretas".into()));
        }
        if p.tipo == "VENCIMIENTO_LOTE" && a.tipo != "LOTE" {
            return Err(ErrorApp::Validacion("Un descuento por vencimiento se aplica a lotes".into()));
        }
    }
    let tx = escritura(c)?;
    let fechas: (Option<String>, Option<String>) = tx.query_row("SELECT date(?1), date(?2)", params![p.vigente_desde, p.vigente_hasta], |f| Ok((f.get(0)?, f.get(1)?)))?;
    if fechas.0.as_deref() != Some(p.vigente_desde) || (p.vigente_hasta.is_some() && fechas.1.as_deref() != p.vigente_hasta) {
        return Err(ErrorApp::Validacion("Las fechas de vigencia deben tener la forma AAAA-MM-DD".into()));
    }
    if p.vigente_hasta.is_some_and(|h| h < p.vigente_desde) {
        return Err(ErrorApp::Validacion("La vigencia termina antes de empezar".into()));
    }
    tx.execute(
        "INSERT INTO promocion(nombre, tipo, porcentaje_pb, monto_centavos, cantidad_minima, solo_clientes, vigente_desde, vigente_hasta)
         VALUES (?,?,?,?,?,?,?,?)",
        params![p.nombre.trim(), p.tipo, p.porcentaje_pb, p.monto_centavos, p.cantidad_minima, p.solo_clientes as i64, p.vigente_desde, p.vigente_hasta],
    )?;
    let id = tx.last_insert_rowid();
    for a in p.alcances {
        let columna = COLUMNA.iter().find(|(t, _)| *t == a.tipo).map(|(_, c)| *c).expect("validado arriba");
        tx.execute(&format!("INSERT INTO promocion_alcance(promocion_id, {columna}) VALUES (?, ?)"), params![id, a.id])?;
    }
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "PROMOCION_CREADA").entidad("promocion", id).detalle(json!({
            "nombre": p.nombre.trim(), "tipo": p.tipo, "porcentajePb": p.porcentaje_pb, "montoCentavos": p.monto_centavos, "alcances": p.alcances.len()
        })),
        ahora,
    )?;
    tx.commit()?;
    Ok(id)
}

pub fn cambiar_activo(c: &mut Connection, promocion_id: i64, activo: bool, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    let n = tx.execute("UPDATE promocion SET activo = ?1 WHERE id = ?2 AND activo <> ?1", params![activo as i64, promocion_id])?;
    if n == 0 {
        let existe: Option<i64> = tx.query_row("SELECT id FROM promocion WHERE id = ?", [promocion_id], |f| f.get(0)).optional()?;
        existe.ok_or_else(|| ErrorApp::NoEncontrado("Promoción no encontrada".into()))?;
        return Ok(());
    }
    let accion = if activo { "PROMOCION_ACTIVADA" } else { "PROMOCION_DESACTIVADA" };
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), accion).entidad("promocion", promocion_id), ahora)?;
    tx.commit()?;
    Ok(())
}

/// Promociones de Fase 1 vigentes hoy que alcanzan a esta línea y cumplen la cantidad mínima.
/// `con_cliente` habilita las que son solo para clientes identificados.
pub fn aplicables(c: &Connection, presentacion_id: i64, cantidad: i64, hoy_local: &str, con_cliente: bool) -> Resultado<Vec<PromoAplicable>> {
    let mut st = c.prepare(
        "SELECT DISTINCT p.id, p.nombre, p.tipo, p.porcentaje_pb, p.monto_centavos, a.lote_id
         FROM promocion p JOIN promocion_alcance a ON a.promocion_id = p.id
         JOIN presentacion pr ON pr.id = ?1 JOIN producto pd ON pd.id = pr.producto_id
         WHERE p.activo = 1 AND p.tipo IN ('PORCENTAJE','MONTO_FIJO','VENCIMIENTO_LOTE')
           AND p.vigente_desde <= ?3 AND (p.vigente_hasta IS NULL OR p.vigente_hasta >= ?3)
           AND p.cantidad_minima <= ?2 AND (p.solo_clientes = 0 OR ?4 = 1)
           AND (a.producto_id = pd.id OR a.presentacion_id = pr.id OR a.laboratorio_id = pd.laboratorio_id
                OR a.categoria_control_id = pd.categoria_control_id
                OR a.lote_id IN (SELECT id FROM lote WHERE producto_id = pd.id))
         ORDER BY p.id",
    )?;
    let filas = st
        .query_map(params![presentacion_id, cantidad, hoy_local, con_cliente as i64], |f| {
            let tipo: String = f.get(2)?;
            let pb: Option<i64> = f.get(3)?;
            let monto: Option<i64> = f.get(4)?;
            let beneficio = match (tipo.as_str(), pb, monto) {
                (_, Some(pb), _) => Beneficio::Porcentaje(pb),
                ("MONTO_FIJO", None, Some(m)) => Beneficio::MontoPorPresentacion(m),
                (_, None, Some(m)) => Beneficio::MontoPorUnidadBase(m),
                _ => Beneficio::Porcentaje(0),
            };
            Ok(PromoAplicable { id: f.get(0)?, nombre: f.get(1)?, beneficio, lote_id: f.get(5)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaTope {
    pub rol: String,
    pub nombre: String,
    /// 0 si el rol no tiene fila: cualquier descuento manual necesita autorización.
    pub max_manual_pb: i64,
    pub puede_autorizar: bool,
}

pub fn topes(c: &Connection) -> Resultado<Vec<FilaTope>> {
    let mut st = c.prepare(
        "SELECT r.codigo, r.nombre, coalesce(t.max_manual_pb, 0), coalesce(t.puede_autorizar, 0)
         FROM rol r LEFT JOIN tope_descuento_rol t ON t.rol = r.codigo WHERE r.activo = 1 ORDER BY r.es_sistema DESC, r.nombre",
    )?;
    let filas = st
        .query_map([], |f| Ok(FilaTope { rol: f.get(0)?, nombre: f.get(1)?, max_manual_pb: f.get(2)?, puede_autorizar: f.get::<_, i64>(3)? != 0 }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

pub fn guardar_tope(c: &mut Connection, rol: &str, max_manual_pb: i64, puede_autorizar: bool, usuario_id: i64, ahora: &str) -> Resultado<()> {
    if !(0..=10_000).contains(&max_manual_pb) {
        return Err(ErrorApp::Validacion("El tope debe estar entre 0 % y 100 %".into()));
    }
    let tx = escritura(c)?;
    let antes: Option<(i64, i64)> = tx
        .query_row("SELECT max_manual_pb, puede_autorizar FROM tope_descuento_rol WHERE rol = ?", [rol], |f| Ok((f.get(0)?, f.get(1)?)))
        .optional()?;
    tx.execute(
        "INSERT INTO tope_descuento_rol(rol, max_manual_pb, puede_autorizar) VALUES (?1, ?2, ?3)
         ON CONFLICT(rol) DO UPDATE SET max_manual_pb = excluded.max_manual_pb, puede_autorizar = excluded.puede_autorizar",
        params![rol, max_manual_pb, puede_autorizar as i64],
    )?;
    auditoria::registrar(
        &tx,
        &Evento::nuevo(Some(usuario_id), "TOPE_DESCUENTO_CAMBIADO").detalle(json!({
            "rol": rol, "antes": antes.map(|a| json!({ "maxManualPb": a.0, "puedeAutorizar": a.1 != 0 })),
            "despues": { "maxManualPb": max_manual_pb, "puedeAutorizar": puede_autorizar }
        })),
        ahora,
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::catalogo::{alta_producto, AltaProducto, EntradaStock, NuevoProducto};
    use crate::aplicacion::inicio;

    const HOY: &str = "2026-12-02 12:00:00";

    fn base() -> (Connection, i64, i64) {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        let p = alta_producto(
            &mut c,
            &AltaProducto {
                producto: NuevoProducto { codigo_interno: "A", nombre_comercial: "Aspirina", tipo: "OTRO", categoria: "LIBRE", es_antimicrobiano: false, unidad_base: "u", precio_base_centavos: 100 },
                codigo_barras: None,
                entrada: Some(EntradaStock { producto_id: 0, numero_lote: "L1", vencimiento: Some("2027-01-31"), ubicacion_id: 1, cantidad_base: 10, tipo: "SALDO_INICIAL", clave_operacion: "e1" }),
            },
            1,
            HOY,
        )
        .unwrap();
        (c, p.producto_id, p.presentacion_base_id)
    }

    fn nueva<'a>(tipo: &'a str, pb: Option<i64>, monto: Option<i64>, alcances: &'a [Alcance]) -> NuevaPromocion<'a> {
        NuevaPromocion { nombre: "Promo", tipo, porcentaje_pb: pb, monto_centavos: monto, cantidad_minima: 1, solo_clientes: false, vigente_desde: "2026-12-01", vigente_hasta: Some("2026-12-31"), alcances }
    }

    fn al(tipo: &str, id: i64) -> Alcance {
        Alcance { tipo: tipo.into(), id, descripcion: String::new() }
    }

    #[test]
    fn crea_valida_y_encuentra_las_aplicables() {
        let (mut c, producto, pres) = base();
        let lote: i64 = c.query_row("SELECT id FROM lote", [], |f| f.get(0)).unwrap();
        let p10 = crear(&mut c, &nueva("PORCENTAJE", Some(1000), None, &[al("PRODUCTO", producto)]), 1, HOY).unwrap();
        let venc = crear(&mut c, &nueva("VENCIMIENTO_LOTE", Some(3000), None, &[al("LOTE", lote)]), 1, HOY).unwrap();
        // Incoherencias que se rechazan antes de llegar a la base.
        assert!(crear(&mut c, &nueva("MONTO_FIJO", None, Some(50), &[al("PRODUCTO", producto)]), 1, HOY).is_err());
        assert!(crear(&mut c, &nueva("PORCENTAJE", Some(1000), Some(5), &[al("PRODUCTO", producto)]), 1, HOY).is_err());
        assert!(crear(&mut c, &nueva("NXM", None, None, &[al("PRODUCTO", producto)]), 1, HOY).is_err());
        assert!(crear(&mut c, &nueva("PORCENTAJE", Some(1000), None, &[]), 1, HOY).is_err());
        let ap = aplicables(&c, pres, 1, "2026-12-02", false).unwrap();
        assert_eq!(ap.iter().map(|p| (p.id, p.lote_id)).collect::<Vec<_>>(), vec![(p10, None), (venc, Some(lote))]);
        assert!(aplicables(&c, pres, 1, "2027-01-01", false).unwrap().is_empty()); // fuera de vigencia
        cambiar_activo(&mut c, p10, false, 1, HOY).unwrap();
        assert_eq!(aplicables(&c, pres, 1, "2026-12-02", false).unwrap().len(), 1);
        let l = listar(&c, true).unwrap();
        assert_eq!(l.len(), 2);
        assert!(l.iter().any(|f| f.alcances[0].descripcion.contains("lote L1")));
    }

    #[test]
    fn cantidad_minima_y_solo_clientes() {
        let (mut c, _, pres) = base();
        let alc = [al("PRESENTACION", pres)];
        let p = NuevaPromocion { cantidad_minima: 3, solo_clientes: true, ..nueva("MONTO_FIJO", None, Some(20), &alc) };
        crear(&mut c, &p, 1, HOY).unwrap();
        assert!(aplicables(&c, pres, 2, "2026-12-02", true).unwrap().is_empty());
        assert!(aplicables(&c, pres, 3, "2026-12-02", false).unwrap().is_empty());
        assert_eq!(aplicables(&c, pres, 3, "2026-12-02", true).unwrap()[0].beneficio, Beneficio::MontoPorPresentacion(20));
    }

    #[test]
    fn topes_por_rol() {
        let (mut c, _, _) = base();
        assert!(topes(&c).unwrap().iter().all(|t| t.max_manual_pb == 0 && !t.puede_autorizar));
        guardar_tope(&mut c, "SUPERVISOR", 2000, true, 1, HOY).unwrap();
        guardar_tope(&mut c, "SUPERVISOR", 1500, true, 1, HOY).unwrap();
        let sup = topes(&c).unwrap().into_iter().find(|t| t.rol == "SUPERVISOR").unwrap();
        assert_eq!((sup.max_manual_pb, sup.puede_autorizar), (1500, true));
        assert!(guardar_tope(&mut c, "SUPERVISOR", 10_001, true, 1, HOY).is_err());
        assert!(guardar_tope(&mut c, "NO_EXISTE", 100, false, 1, HOY).is_err());
    }
}
