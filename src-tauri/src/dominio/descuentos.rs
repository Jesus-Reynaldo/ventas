//! Repartos exactos en centavos por el método del mayor resto (descuento global de una compra, CP13 de 006).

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

#[cfg(test)]
mod pruebas {
    use super::*;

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
}
