//! Cálculo de promociones y descuentos de una venta (orden y redondeo de `002_promociones_fidelidad.md`).
//! Todo en centavos enteros: porcentajes en puntos básicos con redondeo HALF-UP, y repartos exactos por el
//! método del mayor resto. La base de datos vuelve a comprobar la no acumulación y los topes.

/// Reparte `total` en proporción a `pesos` por el método del mayor resto: cada parte queda a menos de un
/// centavo de su proporción exacta (nunca supera su peso si `total` no supera la suma) y los empates de
/// resto van a la primera posición.
pub fn prorratear(total: i64, pesos: &[i64]) -> Vec<i64> {
    let suma: i64 = pesos.iter().sum();
    if suma == 0 {
        return vec![0; pesos.len()];
    }
    let mut partes: Vec<i64> = pesos.iter().map(|p| total * p / suma).collect();
    let mut faltan = total - partes.iter().sum::<i64>();
    let mut por_resto: Vec<usize> = (0..pesos.len()).collect();
    por_resto.sort_by_key(|&i| std::cmp::Reverse(total * pesos[i] % suma));
    for i in por_resto {
        if faltan == 0 {
            break;
        }
        partes[i] += 1;
        faltan -= 1;
    }
    partes
}

/// a / b redondeado HALF-UP, para a y b positivos.
fn dividir_half_up(a: i64, b: i64) -> i64 {
    (2 * a + b) / (2 * b)
}

/// Porcentaje en puntos básicos de un monto, HALF-UP.
pub fn porcentaje(monto: i64, pb: i64) -> i64 {
    dividir_half_up(monto * pb, 10_000)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beneficio {
    /// Puntos básicos sobre el bruto del tramo (`PORCENTAJE`, o `VENCIMIENTO_LOTE` con porcentaje).
    Porcentaje(i64),
    /// Centavos por unidad de la presentación vendida (`MONTO_FIJO`).
    MontoPorPresentacion(i64),
    /// Centavos por unidad base (`VENCIMIENTO_LOTE` con monto: un tramo puede no completar una presentación).
    MontoPorUnidadBase(i64),
}

/// Promoción que ya pasó los filtros de vigencia, alcance y cantidad mínima para una línea.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromoAplicable {
    pub id: i64,
    pub nombre: String,
    pub beneficio: Beneficio,
    /// Si el alcance es un lote, solo vale para el tramo de ese lote.
    pub lote_id: Option<i64>,
}

/// Parte de una línea servida por un lote (los tramos del mismo lote en varias ubicaciones van juntos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grupo {
    pub lote_id: i64,
    pub cantidad_base: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescuentoGrupo {
    pub lote_id: i64,
    pub bruto: i64,
    /// La promoción elegida y su monto, si alguna da beneficio.
    pub promo: Option<(i64, String, i64)>,
}

fn monto_de(b: Beneficio, bruto: i64, cantidad_base: i64, factor: i64) -> i64 {
    let m = match b {
        Beneficio::Porcentaje(pb) => porcentaje(bruto, pb),
        Beneficio::MontoPorPresentacion(c) => dividir_half_up(c * cantidad_base, factor),
        Beneficio::MontoPorUnidadBase(c) => c * cantidad_base,
    };
    m.min(bruto)
}

/// Paso 3: en cada lote de la línea, la promoción de mayor beneficio; si empatan, la de menor id.
pub fn promociones_de_linea(bruto_linea: i64, factor: i64, grupos: &[Grupo], promos: &[PromoAplicable]) -> Vec<DescuentoGrupo> {
    let brutos = prorratear(bruto_linea, &grupos.iter().map(|g| g.cantidad_base).collect::<Vec<_>>());
    grupos
        .iter()
        .zip(brutos)
        .map(|(g, bruto)| {
            let mejor = promos
                .iter()
                .filter(|p| p.lote_id.is_none_or(|l| l == g.lote_id))
                .map(|p| (p, monto_de(p.beneficio, bruto, g.cantidad_base, factor)))
                .filter(|(_, m)| *m > 0)
                .max_by(|(a, ma), (b, mb)| ma.cmp(mb).then(b.id.cmp(&a.id)));
            DescuentoGrupo { lote_id: g.lote_id, bruto, promo: mejor.map(|(p, m)| (p.id, p.nombre.clone(), m)) }
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn promo(id: i64, b: Beneficio, lote: Option<i64>) -> PromoAplicable {
        PromoAplicable { id, nombre: format!("P{id}"), beneficio: b, lote_id: lote }
    }

    #[test]
    fn el_prorrateo_es_exacto_y_no_pasa_de_ningun_peso() {
        assert_eq!(prorratear(10, &[5, 5, 1]), vec![5, 4, 1]);
        assert_eq!(prorratear(0, &[5, 5]), vec![0, 0]);
        assert_eq!(prorratear(3, &[0, 0]), vec![0, 0]);
        assert_eq!(prorratear(1, &[1, 1]), vec![1, 0]); // empate: a la primera
        for (total, pesos) in [(11, vec![5, 5, 1]), (100, vec![1, 1, 98]), (7, vec![3, 3, 3]), (999, vec![1000, 1])] {
            let p = prorratear(total, &pesos);
            assert_eq!(p.iter().sum::<i64>(), total);
            assert!(p.iter().zip(&pesos).all(|(a, b)| a <= b));
        }
    }

    #[test]
    fn porcentaje_half_up() {
        assert_eq!(porcentaje(1005, 1000), 101); // 100,5 sube
        assert_eq!(porcentaje(1004, 1000), 100);
        assert_eq!(porcentaje(333, 3333), 111);
    }

    #[test]
    fn elige_la_mejor_promocion_por_lote() {
        // 10 unidades a 1,00: 6 del lote 1 y 4 del lote 2. El lote 2 tiene 50 % por vencimiento.
        let grupos = [Grupo { lote_id: 1, cantidad_base: 6 }, Grupo { lote_id: 2, cantidad_base: 4 }];
        let promos = [promo(7, Beneficio::Porcentaje(1000), None), promo(9, Beneficio::Porcentaje(5000), Some(2))];
        let r = promociones_de_linea(1000, 1, &grupos, &promos);
        assert_eq!(r[0], DescuentoGrupo { lote_id: 1, bruto: 600, promo: Some((7, "P7".into(), 60)) });
        assert_eq!(r[1], DescuentoGrupo { lote_id: 2, bruto: 400, promo: Some((9, "P9".into(), 200)) });
    }

    #[test]
    fn empate_gana_el_menor_id_y_nunca_supera_el_bruto() {
        let grupos = [Grupo { lote_id: 1, cantidad_base: 2 }];
        let iguales = [promo(5, Beneficio::Porcentaje(1000), None), promo(3, Beneficio::Porcentaje(1000), None)];
        assert_eq!(promociones_de_linea(1000, 1, &grupos, &iguales)[0].promo.as_ref().unwrap().0, 3);
        let grande = [promo(1, Beneficio::MontoPorUnidadBase(900), None)];
        assert_eq!(promociones_de_linea(1000, 1, &grupos, &grande)[0].promo.as_ref().unwrap().2, 1000);
        // Monto fijo por caja x10: 3 tabletas sueltas reciben 3/10 del monto.
        let caja = [promo(1, Beneficio::MontoPorPresentacion(500), None)];
        assert_eq!(promociones_de_linea(900, 10, &[Grupo { lote_id: 1, cantidad_base: 3 }], &caja)[0].promo.as_ref().unwrap().2, 150);
        assert!(promociones_de_linea(1000, 1, &grupos, &[])[0].promo.is_none());
    }
}
