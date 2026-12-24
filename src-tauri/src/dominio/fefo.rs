//! FEFO (primero vence, primero sale): reparte una cantidad entre lotes ya ordenados.
//!
//! La consulta SQL entrega los lotes vendibles ordenados por vencimiento (los sin fecha al final),
//! sin vencidos ni bloqueados (ver "Consulta FEFO" en `001_catalogo_lotes.sql`). Aquí solo se
//! reparte; la base vuelve a verificar vencimiento, estado y ubicación al insertar el movimiento.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoteVendible {
    pub lote_id: i64,
    pub ubicacion_id: i64,
    pub disponible: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tramo {
    pub lote_id: i64,
    pub ubicacion_id: i64,
    pub cantidad_base: i64,
}

/// Reparte `cantidad` entre `lotes` en el orden recibido. Si no alcanza devuelve `Err(faltan)`
/// y no se toma nada (S9: se rechaza la operación completa).
pub fn asignar(lotes: &[LoteVendible], cantidad: i64) -> Result<Vec<Tramo>, i64> {
    let mut falta = cantidad;
    let mut tramos = Vec::new();
    for l in lotes.iter().filter(|l| l.disponible > 0) {
        if falta == 0 {
            break;
        }
        let toma = falta.min(l.disponible);
        tramos.push(Tramo { lote_id: l.lote_id, ubicacion_id: l.ubicacion_id, cantidad_base: toma });
        falta -= toma;
    }
    if falta > 0 { Err(falta) } else { Ok(tramos) }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn l(lote_id: i64, disponible: i64) -> LoteVendible {
        LoteVendible { lote_id, ubicacion_id: 1, disponible }
    }

    #[test]
    fn toma_del_primer_lote_si_alcanza() {
        let t = asignar(&[l(1, 50), l(2, 50)], 30).unwrap();
        assert_eq!(t, vec![Tramo { lote_id: 1, ubicacion_id: 1, cantidad_base: 30 }]);
    }

    #[test]
    fn una_linea_puede_usar_varios_lotes() {
        let t = asignar(&[l(1, 20), l(2, 50)], 30).unwrap();
        let v: Vec<_> = t.iter().map(|t| (t.lote_id, t.cantidad_base)).collect();
        assert_eq!(v, [(1, 20), (2, 10)]);
    }

    #[test]
    fn cantidad_exacta_agota_sin_tramos_de_cero() {
        let t = asignar(&[l(1, 20), l(2, 50)], 20).unwrap();
        assert_eq!(t.len(), 1);
    }

    #[test]
    fn si_no_alcanza_informa_cuanto_falta() {
        assert_eq!(asignar(&[l(1, 20), l(2, 5)], 30), Err(5));
        assert_eq!(asignar(&[], 1), Err(1));
    }

    #[test]
    fn ignora_lotes_sin_saldo() {
        let t = asignar(&[l(1, 0), l(2, 10)], 10).unwrap();
        assert_eq!(t[0].lote_id, 2);
    }
}
