//! Ticket térmico de 80 mm (48 columnas en fuente normal) como texto plano.
//!
//! No es una factura: en modo `SIN_FACTURA` lleva la leyenda "NOTA DE VENTA - NO VALIDO COMO
//! FACTURA" (ver 003). La factura SIAT en rollo o carta se define en la Fase 5.

pub const ANCHO: usize = 48;

#[derive(Debug, Clone)]
pub struct LineaTicket {
    pub descripcion: String,
    pub cantidad: i64,
    pub precio_centavos: i64,
    pub neto_centavos: i64,
}

#[derive(Debug, Clone)]
pub struct PagoTicket {
    pub medio: String,
    pub monto_centavos: i64,
    pub entregado_centavos: i64,
}

#[derive(Debug, Clone)]
pub struct DatosTicket {
    pub farmacia: String,
    pub sin_factura: bool,
    pub numero: i64,
    /// Fecha y hora local, `AAAA-MM-DD HH:MM:SS`.
    pub fecha_local: String,
    pub cajero: String,
    pub lineas: Vec<LineaTicket>,
    pub descuento_centavos: i64,
    pub total_centavos: i64,
    pub pagos: Vec<PagoTicket>,
}

pub fn bs(centavos: i64) -> String {
    let signo = if centavos < 0 { "-" } else { "" };
    let c = centavos.abs();
    format!("{signo}{}.{:02}", c / 100, c % 100)
}

fn centrar(t: &str) -> String {
    let n = t.chars().count();
    if n >= ANCHO {
        return t.chars().take(ANCHO).collect();
    }
    format!("{}{t}", " ".repeat((ANCHO - n) / 2))
}

/// `izq` a la izquierda y `der` a la derecha, en una línea de `ANCHO`; si no caben, `izq` se recorta.
fn dos_columnas(izq: &str, der: &str) -> String {
    let d = der.chars().count();
    let maximo = ANCHO.saturating_sub(d + 1);
    let i: String = izq.chars().take(maximo).collect();
    let relleno = ANCHO - i.chars().count() - d;
    format!("{i}{}{der}", " ".repeat(relleno))
}

fn envolver(texto: &str) -> Vec<String> {
    let mut lineas = Vec::new();
    let mut actual = String::new();
    for palabra in texto.split_whitespace() {
        let mut p: String = palabra.to_string();
        while p.chars().count() > ANCHO {
            if !actual.is_empty() {
                lineas.push(std::mem::take(&mut actual));
            }
            lineas.push(p.chars().take(ANCHO).collect());
            p = p.chars().skip(ANCHO).collect();
        }
        let sep = if actual.is_empty() { 0 } else { 1 };
        if actual.chars().count() + sep + p.chars().count() > ANCHO {
            lineas.push(std::mem::take(&mut actual));
        }
        if !actual.is_empty() {
            actual.push(' ');
        }
        actual.push_str(&p);
    }
    if !actual.is_empty() {
        lineas.push(actual);
    }
    lineas
}

pub fn renderizar(t: &DatosTicket) -> String {
    let raya = "-".repeat(ANCHO);
    let mut s: Vec<String> = Vec::new();
    s.push(centrar(&t.farmacia));
    s.push(centrar(if t.sin_factura { "NOTA DE VENTA - NO VALIDO COMO FACTURA" } else { "COMPROBANTE DE VENTA" }));
    s.push(raya.clone());
    s.push(dos_columnas(&format!("Venta N. {}", t.numero), &t.fecha_local));
    s.push(format!("Cajero: {}", t.cajero));
    s.push(raya.clone());
    for l in &t.lineas {
        s.extend(envolver(&l.descripcion));
        s.push(dos_columnas(&format!("  {} x {}", l.cantidad, bs(l.precio_centavos)), &bs(l.neto_centavos)));
    }
    s.push(raya.clone());
    if t.descuento_centavos > 0 {
        s.push(dos_columnas("Descuento", &format!("-{}", bs(t.descuento_centavos))));
    }
    s.push(dos_columnas("TOTAL Bs", &bs(t.total_centavos)));
    for p in &t.pagos {
        s.push(dos_columnas(&p.medio, &bs(p.entregado_centavos)));
        if p.entregado_centavos > p.monto_centavos {
            s.push(dos_columnas("  Vuelto", &bs(p.entregado_centavos - p.monto_centavos)));
        }
    }
    s.push(raya);
    s.push(centrar("Gracias por su compra"));
    s.join("\n")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn datos() -> DatosTicket {
        DatosTicket {
            farmacia: "FARMACIA DEMO".into(),
            sin_factura: true,
            numero: 7,
            fecha_local: "2026-12-01 11:30:00".into(),
            cajero: "Administrador".into(),
            lineas: vec![
                LineaTicket { descripcion: "Paracetamol 500 mg Caja x10".into(), cantidad: 2, precio_centavos: 1200, neto_centavos: 2400 },
                LineaTicket {
                    descripcion: "Producto con un nombre extremadamente largo que no cabe en una sola línea del ticket".into(),
                    cantidad: 1, precio_centavos: 50, neto_centavos: 50,
                },
            ],
            descuento_centavos: 0,
            total_centavos: 2450,
            pagos: vec![PagoTicket { medio: "Efectivo".into(), monto_centavos: 2450, entregado_centavos: 3000 }],
        }
    }

    #[test]
    fn ninguna_linea_supera_el_ancho_del_papel() {
        let t = renderizar(&datos());
        for l in t.lines() {
            assert!(l.chars().count() <= ANCHO, "{l:?}");
        }
    }

    #[test]
    fn muestra_la_leyenda_no_fiscal_el_total_y_el_vuelto() {
        let t = renderizar(&datos());
        assert!(t.contains("NO VALIDO COMO FACTURA"));
        assert!(t.contains("TOTAL Bs") && t.contains("24.50"));
        assert!(t.contains("Vuelto") && t.contains("5.50"));
        assert!(t.contains("2 x 12.00"));
    }

    #[test]
    fn una_venta_no_fiscal_no_dice_comprobante() {
        let mut d = datos();
        d.sin_factura = false;
        let t = renderizar(&d);
        assert!(!t.contains("NO VALIDO") && t.contains("COMPROBANTE DE VENTA"));
    }

    #[test]
    fn formatea_dinero_sin_coma_flotante() {
        assert_eq!(bs(5), "0.05");
        assert_eq!(bs(100_000), "1000.00");
        assert_eq!(bs(-250), "-2.50");
    }
}
