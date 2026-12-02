//! Consultas de lectura para el punto de venta.

use crate::error::Resultado;
use rusqlite::{named_params, Connection, OptionalExtension};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemBusqueda {
    pub presentacion_id: i64,
    pub producto_id: i64,
    pub nombre: String,
    pub presentacion: String,
    pub factor: i64,
    pub precio_centavos: Option<i64>,
    /// Stock vendible (lotes disponibles, no vencidos, en ubicaciones de venta) en unidades de esta presentación.
    pub disponible: i64,
    /// Exige receta, libro o es antimicrobiano: todavía no se puede vender (Fase 4).
    pub requiere_receta: bool,
}

/// Busca por nombre, código interno o código de barras exacto.
pub fn buscar(c: &Connection, texto: &str, ahora: &str, limite: i64) -> Resultado<Vec<ItemBusqueda>> {
    let escapado = texto.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    let patron = format!("%{escapado}%");
    let mut st = c.prepare(
        "SELECT p.id, pr.id, pr.nombre_comercial, p.nombre, p.factor,
                (SELECT precio_centavos FROM precio_presentacion
                 WHERE presentacion_id = p.id AND vigente_desde <= :ahora ORDER BY vigente_desde DESC LIMIT 1),
                coalesce((SELECT sum(e.cantidad) FROM lote l
                          JOIN existencia e ON e.lote_id = l.id JOIN ubicacion u ON u.id = e.ubicacion_id
                          WHERE l.producto_id = pr.id AND l.estado = 'DISPONIBLE' AND u.permite_venta = 1 AND u.activo = 1
                            AND (l.fecha_vencimiento IS NULL OR l.fecha_vencimiento >= date(:ahora, '-4 hours'))), 0) / p.factor,
                (cc.codigo <> 'LIBRE' OR pr.es_antimicrobiano)
         FROM presentacion p
         JOIN producto pr ON pr.id = p.producto_id
         JOIN categoria_control cc ON cc.id = pr.categoria_control_id
         WHERE p.activo = 1 AND p.se_vende = 1 AND pr.activo = 1
           AND (pr.nombre_comercial LIKE :patron ESCAPE '\\' OR pr.codigo_interno LIKE :patron ESCAPE '\\'
                OR EXISTS (SELECT 1 FROM codigo_barras cb WHERE cb.presentacion_id = p.id AND cb.codigo = :exacto))
         ORDER BY pr.nombre_comercial, p.factor
         LIMIT :limite",
    )?;
    let filas = st
        .query_map(
            named_params! { ":ahora": ahora, ":patron": patron, ":exacto": texto.trim(), ":limite": limite },
            |f| {
                Ok(ItemBusqueda {
                    presentacion_id: f.get(0)?,
                    producto_id: f.get(1)?,
                    nombre: f.get(2)?,
                    presentacion: f.get(3)?,
                    factor: f.get(4)?,
                    precio_centavos: f.get(5)?,
                    disponible: f.get(6)?,
                    requiere_receta: f.get(7)?,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnoAbierto {
    pub id: i64,
    pub abierto_en: String,
    pub apertura_centavos: i64,
}

pub fn turno_abierto(c: &Connection, usuario_id: i64) -> Resultado<Option<TurnoAbierto>> {
    Ok(c.query_row(
        "SELECT id, abierto_en, apertura_centavos FROM turno_caja WHERE usuario_id = ? AND estado = 'ABIERTO'",
        [usuario_id],
        |f| Ok(TurnoAbierto { id: f.get(0)?, abierto_en: f.get(1)?, apertura_centavos: f.get(2)? }),
    )
    .optional()?)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::{catalogo, inicio};

    const AHORA: &str = "2026-12-01 15:00:00";

    #[test]
    fn busca_por_nombre_codigo_y_barras_con_stock_por_presentacion() {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        let p = catalogo::crear_producto(
            &mut c,
            &catalogo::NuevoProducto { codigo_interno: "IBU400", nombre_comercial: "Ibuprofeno 400 mg", tipo: "MEDICAMENTO",
                categoria: "LIBRE", es_antimicrobiano: false, unidad_base: "tableta", precio_base_centavos: 100 },
            1, "2026-01-01 00:00:00",
        ).unwrap();
        catalogo::agregar_presentacion(&mut c, p.producto_id, "Caja x10", 10, 900, 1, "2026-01-01 00:00:00").unwrap();
        catalogo::agregar_codigo_barras(&mut c, p.presentacion_base_id, "7770001").unwrap();
        catalogo::registrar_entrada(&mut c, &catalogo::EntradaStock { producto_id: p.producto_id, numero_lote: "L1",
            vencimiento: Some("2027-05-31"), ubicacion_id: 1, cantidad_base: 25, tipo: "SALDO_INICIAL", clave_operacion: "e1" }, 1, AHORA).unwrap();

        let r = buscar(&c, "ibupro", AHORA, 20).unwrap();
        let v: Vec<_> = r.iter().map(|i| (i.presentacion.as_str(), i.disponible, i.precio_centavos)).collect();
        assert_eq!(v, [("tableta", 25, Some(100)), ("Caja x10", 2, Some(900))]);
        assert_eq!(buscar(&c, "ibu400", AHORA, 20).unwrap().len(), 2);
        let por_barras = buscar(&c, "7770001", AHORA, 20).unwrap();
        assert_eq!(por_barras.len(), 1);
        assert_eq!(por_barras[0].presentacion_id, p.presentacion_base_id);
        assert!(buscar(&c, "100%", AHORA, 20).unwrap().is_empty(), "% no es comodín");
        // Un lote vencido no cuenta como disponible.
        assert_eq!(buscar(&c, "ibu", "2027-06-01 15:00:00", 20).unwrap()[0].disponible, 0);
    }

    #[test]
    fn turno_abierto_del_usuario() {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        assert!(turno_abierto(&c, 1).unwrap().is_none());
        crate::aplicacion::caja::abrir_turno(&mut c, 1, 1, 5_000, AHORA).unwrap();
        assert_eq!(turno_abierto(&c, 1).unwrap().unwrap().apertura_centavos, 5_000);
    }
}
