//! Ticket térmico de 80 mm (48 columnas) o 58 mm (32 columnas) como texto plano.
//!
//! No es una factura: en modo `SIN_FACTURA` lleva la leyenda "NOTA DE VENTA - NO VALIDO COMO
//! FACTURA" (ver 003). La factura SIAT en rollo o carta se define en la Fase 5.

/// Columnas por ancho de papel (fuente normal).
pub fn columnas(ancho_mm: i64) -> usize {
    if ancho_mm == 58 { 32 } else { 48 }
}

#[derive(Debug, Clone)]
pub struct LineaTicket {
    pub descripcion: String,
    pub cantidad: i64,
    pub precio_centavos: i64,
    /// Cantidad × precio, antes de descuentos: el descuento de la venta va en su propia línea.
    pub importe_centavos: i64,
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
    pub ancho: usize,
    pub leyenda: Option<String>,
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

fn centrar(t: &str, ancho_cols: usize) -> String {
    let n = t.chars().count();
    if n >= ancho_cols {
        return t.chars().take(ancho_cols).collect();
    }
    format!("{}{t}", " ".repeat((ancho_cols - n) / 2))
}

/// `izq` a la izquierda y `der` a la derecha, en una línea de `ancho_cols`; si no caben, `izq` se recorta.
fn dos_columnas(izq: &str, der: &str, ancho_cols: usize) -> String {
    let d = der.chars().count();
    let maximo = ancho_cols.saturating_sub(d + 1);
    let i: String = izq.chars().take(maximo).collect();
    let relleno = ancho_cols - i.chars().count() - d;
    format!("{i}{}{der}", " ".repeat(relleno))
}

fn envolver(texto: &str, ancho_cols: usize) -> Vec<String> {
    let mut lineas = Vec::new();
    let mut actual = String::new();
    for palabra in texto.split_whitespace() {
        let mut p: String = palabra.to_string();
        while p.chars().count() > ancho_cols {
            if !actual.is_empty() {
                lineas.push(std::mem::take(&mut actual));
            }
            lineas.push(p.chars().take(ancho_cols).collect());
            p = p.chars().skip(ancho_cols).collect();
        }
        let sep = if actual.is_empty() { 0 } else { 1 };
        if actual.chars().count() + sep + p.chars().count() > ancho_cols {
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
    let ancho_cols = t.ancho;
    let raya = "-".repeat(ancho_cols);
    let mut s: Vec<String> = Vec::new();
    // Los textos centrados se envuelven en vez de recortarse: la leyenda "no válido como factura" no puede perderse.
    let titulo = if t.sin_factura { "NOTA DE VENTA - NO VALIDO COMO FACTURA" } else { "COMPROBANTE DE VENTA" };
    for l in envolver(&t.farmacia, ancho_cols).into_iter().chain(envolver(titulo, ancho_cols)) {
        s.push(centrar(&l, ancho_cols));
    }
    s.push(raya.clone());
    s.push(dos_columnas(&format!("Venta N. {}", t.numero), &t.fecha_local, ancho_cols));
    s.push(format!("Cajero: {}", t.cajero));
    s.push(raya.clone());
    for l in &t.lineas {
        s.extend(envolver(&l.descripcion, ancho_cols));
        s.push(dos_columnas(&format!("  {} x {}", l.cantidad, bs(l.precio_centavos)), &bs(l.importe_centavos), ancho_cols));
    }
    s.push(raya.clone());
    if t.descuento_centavos > 0 {
        s.push(dos_columnas("Descuento", &format!("-{}", bs(t.descuento_centavos)), ancho_cols));
    }
    s.push(dos_columnas("TOTAL Bs", &bs(t.total_centavos), ancho_cols));
    for p in &t.pagos {
        s.push(dos_columnas(&p.medio, &bs(p.entregado_centavos), ancho_cols));
        if p.entregado_centavos > p.monto_centavos {
            s.push(dos_columnas("  Vuelto", &bs(p.entregado_centavos - p.monto_centavos), ancho_cols));
        }
    }
    s.push(raya);
    for l in envolver(t.leyenda.as_deref().unwrap_or("Gracias por su compra"), ancho_cols) {
        s.push(centrar(&l, ancho_cols));
    }
    s.join("\n")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn datos() -> DatosTicket {
        DatosTicket {
            farmacia: "FARMACIA DEMO".into(),
            ancho: 48,
            leyenda: None,
            sin_factura: true,
            numero: 7,
            fecha_local: "2026-12-01 11:30:00".into(),
            cajero: "Administrador".into(),
            lineas: vec![
                LineaTicket { descripcion: "Paracetamol 500 mg Caja x10".into(), cantidad: 2, precio_centavos: 1200, importe_centavos: 2400 },
                LineaTicket {
                    descripcion: "Producto con un nombre extremadamente largo que no cabe en una sola línea del ticket".into(),
                    cantidad: 1, precio_centavos: 50, importe_centavos: 50,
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
            assert!(l.chars().count() <= 48, "{l:?}");
        }
    }

    #[test]
    fn en_58_mm_cabe_y_conserva_la_leyenda_completa() {
        let mut d = datos();
        d.ancho = columnas(58);
        assert_eq!(d.ancho, 32);
        let t = renderizar(&d);
        for l in t.lines() {
            assert!(l.chars().count() <= 32, "{l:?}");
        }
        assert!(t.contains("NOTA DE VENTA") && t.contains("NO VALIDO COMO") && t.contains("FACTURA"), "{t}");
    }

    #[test]
    fn la_leyenda_propia_reemplaza_el_agradecimiento() {
        let mut d = datos();
        d.leyenda = Some("Atendemos las 24 horas".into());
        let t = renderizar(&d);
        assert!(t.contains("Atendemos las 24 horas") && !t.contains("Gracias"));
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
