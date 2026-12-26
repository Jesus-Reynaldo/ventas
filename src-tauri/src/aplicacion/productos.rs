//! Consulta y edición del catálogo: productos, presentaciones, códigos de barras y precios.
//! La creación vive en `catalogo.rs`; aquí se lista y se corrige lo ya creado.

use super::auditoria::{self, Evento};
use super::{catalogo, escritura, requerir_texto};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{named_params, params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Map, Value};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaProducto {
    pub producto_id: i64,
    pub codigo_interno: String,
    pub nombre: String,
    pub unidad_base: String,
    pub categoria: String,
    pub controlado: bool,
    pub stock_minimo: i64,
    pub dias_alerta_venc: i64,
    pub activo: bool,
    /// Para el control de cambios simultáneos: se envía de vuelta al guardar.
    pub version: i64,
    pub precio_base_centavos: Option<i64>,
    pub laboratorio_id: Option<i64>,
    pub laboratorio: Option<String>,
    pub linea_id: Option<i64>,
    pub linea: Option<String>,
    pub cadena_frio: bool,
}

/// Productos por nombre, código interno o código de barras exacto.
pub fn listar(c: &Connection, ahora: &str, texto: &str, incluir_inactivos: bool) -> Resultado<Vec<FilaProducto>> {
    let mut st = c.prepare(
        "SELECT p.id, p.codigo_interno, p.nombre_comercial, p.unidad_base, cc.codigo, cc.requiere_libro,
                p.stock_minimo, p.dias_alerta_venc, p.activo, p.version,
                (SELECT pp.precio_centavos FROM precio_presentacion pp JOIN presentacion pr ON pr.id = pp.presentacion_id
                  WHERE pr.producto_id = p.id AND pr.factor = 1 AND pr.activo = 1 AND pp.vigente_desde <= :ahora
                  ORDER BY pp.vigente_desde DESC LIMIT 1),
                p.laboratorio_id, lab.nombre, p.linea_id, li.nombre, p.cadena_frio
         FROM producto p JOIN categoria_control cc ON cc.id = p.categoria_control_id
         LEFT JOIN laboratorio lab ON lab.id = p.laboratorio_id LEFT JOIN linea li ON li.id = p.linea_id
         WHERE (:inactivos = 1 OR p.activo = 1)
           AND (:q = '' OR instr(lower(p.nombre_comercial), lower(:q)) > 0 OR instr(lower(p.codigo_interno), lower(:q)) > 0
                OR EXISTS (SELECT 1 FROM codigo_barras cb JOIN presentacion pr ON pr.id = cb.presentacion_id
                            WHERE pr.producto_id = p.id AND cb.codigo = :q))
         ORDER BY p.activo DESC, p.nombre_comercial COLLATE NOCASE
         LIMIT 300",
    )?;
    let filas = st
        .query_map(named_params! { ":ahora": ahora, ":q": texto.trim(), ":inactivos": incluir_inactivos as i64 }, |f| {
            Ok(FilaProducto {
                producto_id: f.get(0)?,
                codigo_interno: f.get(1)?,
                nombre: f.get(2)?,
                unidad_base: f.get(3)?,
                categoria: f.get(4)?,
                controlado: f.get::<_, i64>(5)? != 0,
                stock_minimo: f.get(6)?,
                dias_alerta_venc: f.get(7)?,
                activo: f.get::<_, i64>(8)? != 0,
                version: f.get(9)?,
                precio_base_centavos: f.get(10)?,
                laboratorio_id: f.get(11)?,
                laboratorio: f.get(12)?,
                linea_id: f.get(13)?,
                linea: f.get(14)?,
                cadena_frio: f.get::<_, i64>(15)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filas)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaPresentacion {
    pub presentacion_id: i64,
    pub nombre: String,
    pub factor: i64,
    pub activo: bool,
    pub precio_centavos: Option<i64>,
    pub codigos: Vec<String>,
}

pub fn presentaciones(c: &Connection, producto_id: i64, ahora: &str) -> Resultado<Vec<FilaPresentacion>> {
    let mut st = c.prepare(
        "SELECT pr.id, pr.nombre, pr.factor, pr.activo,
                (SELECT pp.precio_centavos FROM precio_presentacion pp
                  WHERE pp.presentacion_id = pr.id AND pp.vigente_desde <= ? ORDER BY pp.vigente_desde DESC LIMIT 1)
         FROM presentacion pr WHERE pr.producto_id = ? ORDER BY pr.activo DESC, pr.factor, pr.nombre",
    )?;
    let mut filas = st
        .query_map(params![ahora, producto_id], |f| {
            Ok(FilaPresentacion { presentacion_id: f.get(0)?, nombre: f.get(1)?, factor: f.get(2)?, activo: f.get::<_, i64>(3)? != 0, precio_centavos: f.get(4)?, codigos: vec![] })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut cod = c.prepare("SELECT codigo FROM codigo_barras WHERE presentacion_id = ? ORDER BY codigo")?;
    for p in &mut filas {
        p.codigos = cod.query_map([p.presentacion_id], |f| f.get(0))?.collect::<Result<Vec<String>, _>>()?;
    }
    Ok(filas)
}

pub struct Cambios<'a> {
    pub nombre: &'a str,
    pub stock_minimo: i64,
    pub dias_alerta_venc: i64,
    pub laboratorio_id: Option<i64>,
    /// Opcional; debe ser del mismo laboratorio.
    pub linea_id: Option<i64>,
}

/// Edita los datos que se pueden corregir sin tocar lo que ya tiene movimientos (la unidad base y el código
/// interno no se cambian). `version` es la que vio quien edita: si otra persona guardó antes, se rechaza.
pub fn editar(c: &mut Connection, producto_id: i64, version: i64, n: &Cambios, usuario_id: i64, ahora: &str) -> Resultado<()> {
    requerir_texto(n.nombre, "El nombre")?;
    if n.stock_minimo < 0 {
        return Err(ErrorApp::Validacion("El stock mínimo no puede ser negativo".into()));
    }
    if n.dias_alerta_venc < 0 {
        return Err(ErrorApp::Validacion("Los días de alerta de vencimiento no pueden ser negativos".into()));
    }
    if n.linea_id.is_some() && n.laboratorio_id.is_none() {
        return Err(ErrorApp::Validacion("Elija el laboratorio de la línea".into()));
    }
    let tx = escritura(c)?;
    let antes: (String, i64, i64, i64, Option<i64>, Option<i64>) = tx
        .query_row(
            "SELECT nombre_comercial, stock_minimo, dias_alerta_venc, version, laboratorio_id, linea_id FROM producto WHERE id = ?",
            [producto_id],
            |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?, f.get(4)?, f.get(5)?)),
        )
        .optional()?
        .ok_or_else(|| ErrorApp::NoEncontrado("Producto no encontrado".into()))?;
    if antes.3 != version {
        return Err(ErrorApp::Validacion("Otra persona modificó este producto: vuelva a abrirlo para ver los datos actuales".into()));
    }
    // Un laboratorio o una línea inactivos se conservan si ya estaban, pero no se asignan de nuevo.
    if let Some(lab) = n.laboratorio_id.filter(|l| Some(*l) != antes.4) {
        let activo: Option<i64> = tx.query_row("SELECT activo FROM laboratorio WHERE id = ?", [lab], |f| f.get(0)).optional()?;
        match activo {
            None => return Err(ErrorApp::NoEncontrado("Laboratorio no encontrado".into())),
            Some(0) => return Err(ErrorApp::Validacion("Ese laboratorio está inactivo".into())),
            _ => {}
        }
    }
    if let Some(li) = n.linea_id.filter(|l| Some(*l) != antes.5) {
        let activo: Option<i64> = tx.query_row("SELECT activo FROM linea WHERE id = ?", [li], |f| f.get(0)).optional()?;
        match activo {
            None => return Err(ErrorApp::NoEncontrado("Línea no encontrada".into())),
            Some(0) => return Err(ErrorApp::Validacion("Esa línea está inactiva".into())),
            _ => {}
        }
    }
    tx.execute(
        "UPDATE producto SET nombre_comercial = ?, stock_minimo = ?, dias_alerta_venc = ?, laboratorio_id = ?, linea_id = ?, version = version + 1 WHERE id = ?",
        params![n.nombre.trim(), n.stock_minimo, n.dias_alerta_venc, n.laboratorio_id, n.linea_id, producto_id],
    )?;
    let mut cambios = Map::new();
    let mut anota = |campo: &str, a: Value, d: Value| {
        if a != d {
            cambios.insert(campo.into(), json!({ "antes": a, "despues": d }));
        }
    };
    anota("nombre", json!(antes.0), json!(n.nombre.trim()));
    anota("stockMinimo", json!(antes.1), json!(n.stock_minimo));
    anota("diasAlertaVenc", json!(antes.2), json!(n.dias_alerta_venc));
    anota("laboratorioId", json!(antes.4), json!(n.laboratorio_id));
    anota("lineaId", json!(antes.5), json!(n.linea_id));
    if !cambios.is_empty() {
        auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), "PRODUCTO_EDITADO").entidad("producto", producto_id).detalle(Value::Object(cambios)), ahora)?;
    }
    tx.commit()?;
    Ok(())
}

/// Un producto con saldo no se desactiva: dejaría de verse en existencias con stock real.
pub fn cambiar_activo(c: &mut Connection, producto_id: i64, activo: bool, usuario_id: i64, ahora: &str) -> Resultado<()> {
    let tx = escritura(c)?;
    let actual: Option<i64> = tx.query_row("SELECT activo FROM producto WHERE id = ?", [producto_id], |f| f.get(0)).optional()?;
    let actual = actual.ok_or_else(|| ErrorApp::NoEncontrado("Producto no encontrado".into()))?;
    if (actual != 0) == activo {
        return Ok(());
    }
    if !activo {
        let saldo: i64 = tx.query_row(
            "SELECT coalesce(sum(e.cantidad), 0) FROM existencia e JOIN lote l ON l.id = e.lote_id WHERE l.producto_id = ? AND l.estado <> 'ANULADO'",
            [producto_id],
            |f| f.get(0),
        )?;
        if saldo > 0 {
            return Err(ErrorApp::Validacion(format!("El producto tiene {saldo} en existencia: déjelo en cero (venta, ajuste o baja) antes de desactivarlo")));
        }
    }
    tx.execute("UPDATE producto SET activo = ?, version = version + 1 WHERE id = ?", params![activo as i64, producto_id])?;
    auditoria::registrar(&tx, &Evento::nuevo(Some(usuario_id), if activo { "PRODUCTO_ACTIVADO" } else { "PRODUCTO_DESACTIVADO" }).entidad("producto", producto_id), ahora)?;
    tx.commit()?;
    Ok(())
}

/// Presentación nueva (caja, blíster...). El factor es cuántas unidades base contiene; la base (factor 1) se crea con el producto.
pub fn nueva_presentacion(c: &mut Connection, producto_id: i64, nombre: &str, factor: i64, precio_centavos: i64, usuario_id: i64, ahora: &str) -> Resultado<i64> {
    requerir_texto(nombre, "El nombre de la presentación")?;
    if factor < 2 {
        return Err(ErrorApp::Validacion("El factor debe ser 2 o más: la presentación de una unidad es la base del producto".into()));
    }
    let existe: i64 = c.query_row("SELECT count(*) FROM presentacion WHERE producto_id = ? AND lower(nombre) = lower(?)", params![producto_id, nombre.trim()], |f| f.get(0))?;
    if existe > 0 {
        return Err(ErrorApp::Validacion("Ese producto ya tiene una presentación con ese nombre".into()));
    }
    catalogo::agregar_presentacion(c, producto_id, nombre, factor, precio_centavos, usuario_id, ahora)
}

/// Código de barras para una presentación; si ya lo usa otra, dice cuál.
pub fn nuevo_codigo_barras(c: &Connection, presentacion_id: i64, codigo: &str) -> Resultado<()> {
    requerir_texto(codigo, "El código de barras")?;
    let dueno: Option<String> = c
        .query_row(
            "SELECT p.nombre_comercial || ' (' || pr.nombre || ')' FROM codigo_barras cb
             JOIN presentacion pr ON pr.id = cb.presentacion_id JOIN producto p ON p.id = pr.producto_id WHERE cb.codigo = ?",
            [codigo.trim()],
            |f| f.get(0),
        )
        .optional()?;
    if let Some(d) = dueno {
        return Err(ErrorApp::Validacion(format!("Ese código de barras ya pertenece a {d}")));
    }
    catalogo::agregar_codigo_barras(c, presentacion_id, codigo)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::catalogo::{alta_producto, AltaProducto, NuevoProducto};
    use crate::aplicacion::inicio;

    const T0: &str = "2026-12-01 10:00:00";
    const T1: &str = "2026-12-02 10:00:00";

    fn base() -> Connection {
        let mut c = crate::bd::en_memoria().unwrap();
        inicio::sembrar_minimo(&mut c, "2026-01-01 00:00:00").unwrap();
        c
    }

    fn producto(c: &mut Connection, codigo: &str, nombre: &str, barras: Option<&str>) -> i64 {
        alta_producto(
            c,
            &AltaProducto {
                producto: NuevoProducto { codigo_interno: codigo, nombre_comercial: nombre, tipo: "OTRO", categoria: "LIBRE", es_antimicrobiano: false, unidad_base: "tableta", precio_base_centavos: 150 },
                codigo_barras: barras,
                entrada: None,
            },
            1,
            T0,
        )
        .unwrap()
        .producto_id
    }

    fn cambios(nombre: &str, minimo: i64, dias: i64) -> Cambios<'_> {
        Cambios { nombre, stock_minimo: minimo, dias_alerta_venc: dias, laboratorio_id: None, linea_id: None }
    }

    #[test]
    fn lista_con_precio_y_busca_por_nombre_codigo_o_barras() {
        let mut c = base();
        producto(&mut c, "PARA500", "Paracetamol 500 mg", Some("777001"));
        producto(&mut c, "IBU400", "Ibuprofeno 400 mg", None);
        let todos = listar(&c, T1, "", false).unwrap();
        assert_eq!(todos.len(), 2);
        assert_eq!(todos[0].nombre, "Ibuprofeno 400 mg"); // por nombre
        assert_eq!(todos[1].precio_base_centavos, Some(150));
        assert_eq!(listar(&c, T1, "paraCET", false).unwrap().len(), 1);
        assert_eq!(listar(&c, T1, "ibu400", false).unwrap().len(), 1);
        assert_eq!(listar(&c, T1, "777001", false).unwrap()[0].codigo_interno, "PARA500");
        assert!(listar(&c, T1, "77700", false).unwrap().is_empty()); // el código de barras es exacto
    }

    #[test]
    fn editar_cambia_los_datos_audita_y_sube_la_version() {
        let mut c = base();
        let p = producto(&mut c, "A", "Aspirina", None);
        let v = listar(&c, T1, "", false).unwrap()[0].version;
        editar(&mut c, p, v, &cambios("Aspirina 100 mg", 20, 60), 1, T1).unwrap();
        let f = &listar(&c, T1, "", false).unwrap()[0];
        assert_eq!((f.nombre.as_str(), f.stock_minimo, f.dias_alerta_venc, f.version), ("Aspirina 100 mg", 20, 60, v + 1));
        let det: String = c.query_row("SELECT detalle FROM auditoria WHERE accion = 'PRODUCTO_EDITADO'", [], |f| f.get(0)).unwrap();
        assert!(det.contains("stockMinimo") && det.contains("Aspirina 100 mg"));
        // Sin cambios no se audita.
        editar(&mut c, p, v + 1, &cambios("Aspirina 100 mg", 20, 60), 1, T1).unwrap();
        let n: i64 = c.query_row("SELECT count(*) FROM auditoria WHERE accion = 'PRODUCTO_EDITADO'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn dos_personas_no_se_pisan_y_los_datos_invalidos_se_rechazan() {
        let mut c = base();
        let p = producto(&mut c, "A", "Aspirina", None);
        let v = listar(&c, T1, "", false).unwrap()[0].version;
        editar(&mut c, p, v, &cambios("Aspirina B", 1, 90), 1, T1).unwrap();
        // La segunda persona todavía tiene la versión vieja.
        let e = editar(&mut c, p, v, &cambios("Aspirina C", 1, 90), 1, T1).unwrap_err();
        assert_eq!(e.codigo(), "VALIDACION");
        assert_eq!(listar(&c, T1, "", false).unwrap()[0].nombre, "Aspirina B");
        let v = v + 1;
        assert!(editar(&mut c, p, v, &cambios("  ", 1, 90), 1, T1).is_err());
        assert!(editar(&mut c, p, v, &cambios("X", -1, 90), 1, T1).is_err());
        assert!(editar(&mut c, p, v, &cambios("X", 1, -5), 1, T1).is_err());
        assert_eq!(editar(&mut c, 999, 1, &cambios("X", 1, 1), 1, T1).unwrap_err().codigo(), "NO_ENCONTRADO");
    }

    #[test]
    fn asigna_laboratorio_y_linea_del_mismo_laboratorio() {
        use crate::aplicacion::laboratorios as labs;
        let mut c = base();
        let p = producto(&mut c, "A", "Aspirina", None);
        let bago = labs::crear_laboratorio(&mut c, "Bagó", 1, T0).unwrap();
        let inti = labs::crear_laboratorio(&mut c, "Inti", 1, T0).unwrap();
        let ped = labs::crear_linea(&mut c, bago, "Pediátrica", 1, T0).unwrap();
        let con = |lab, li| Cambios { nombre: "Aspirina", stock_minimo: 0, dias_alerta_venc: 90, laboratorio_id: lab, linea_id: li };
        editar(&mut c, p, 1, &con(Some(bago), Some(ped)), 1, T1).unwrap();
        let f = &listar(&c, T1, "", false).unwrap()[0];
        assert_eq!((f.laboratorio.as_deref(), f.linea.as_deref()), (Some("Bagó"), Some("Pediátrica")));
        // La línea de otro laboratorio la rechaza el trigger de 001; sin laboratorio, la validación.
        assert_eq!(editar(&mut c, p, 2, &con(Some(inti), Some(ped)), 1, T1).unwrap_err().codigo(), "REGLA_NEGOCIO");
        assert!(editar(&mut c, p, 2, &con(None, Some(ped)), 1, T1).is_err());
        // Si el laboratorio se desactiva, el producto lo conserva al guardar otros cambios, pero no se asigna a otro.
        labs::cambiar_activo_laboratorio(&mut c, bago, false, 1, T1).unwrap();
        editar(&mut c, p, 2, &Cambios { stock_minimo: 5, ..con(Some(bago), Some(ped)) }, 1, T1).unwrap();
        let q = producto(&mut c, "B", "Ibuprofeno", None);
        assert!(editar(&mut c, q, 1, &Cambios { nombre: "Ibuprofeno", ..con(Some(bago), None) }, 1, T1).is_err());
        editar(&mut c, p, 3, &con(None, None), 1, T1).unwrap();
        assert_eq!(listar(&c, T1, "aspirina", false).unwrap()[0].laboratorio_id, None);
    }

    #[test]
    fn no_se_desactiva_un_producto_con_saldo() {
        let mut c = base();
        let p = producto(&mut c, "A", "Aspirina", None);
        let e = catalogo::EntradaStock { producto_id: p, numero_lote: "L1", vencimiento: Some("2027-12-31"), ubicacion_id: 1, cantidad_base: 5, tipo: "SALDO_INICIAL", clave_operacion: "k" };
        catalogo::registrar_entrada(&mut c, &e, 1, T0).unwrap();
        assert!(cambiar_activo(&mut c, p, false, 1, T1).is_err());
        let lote: i64 = c.query_row("SELECT id FROM lote WHERE producto_id = ?", [p], |f| f.get(0)).unwrap();
        let ajuste = crate::aplicacion::stock::Ajuste { lote_id: lote, ubicacion_id: 1, tipo: "AJUSTE", cantidad: -5, motivo: Some("Prueba"), clave_operacion: "k2" };
        crate::aplicacion::stock::ajustar(&mut c, &ajuste, 1, T0).unwrap();
        cambiar_activo(&mut c, p, false, 1, T1).unwrap();
        assert!(listar(&c, T1, "", false).unwrap().is_empty());
        assert_eq!(listar(&c, T1, "", true).unwrap().len(), 1);
        cambiar_activo(&mut c, p, true, 1, T1).unwrap();
        assert_eq!(listar(&c, T1, "", false).unwrap().len(), 1);
    }

    #[test]
    fn presentaciones_con_precio_vigente_y_codigos() {
        let mut c = base();
        let p = producto(&mut c, "A", "Aspirina", Some("111"));
        let caja = nueva_presentacion(&mut c, p, "Caja x100", 100, 12_000, 1, T0).unwrap();
        nuevo_codigo_barras(&c, caja, "222").unwrap();
        let ps = presentaciones(&c, p, T1).unwrap();
        assert_eq!(ps.len(), 2);
        assert_eq!((ps[0].factor, ps[0].precio_centavos, ps[0].codigos.clone()), (1, Some(150), vec!["111".to_string()]));
        assert_eq!((ps[1].factor, ps[1].precio_centavos, ps[1].codigos.clone()), (100, Some(12_000), vec!["222".to_string()]));
        // Un cambio de precio posterior no altera lo que se veía antes.
        catalogo::cambiar_precio(&mut c, caja, 13_000, 1, T1).unwrap();
        assert_eq!(presentaciones(&c, p, T0).unwrap()[1].precio_centavos, Some(12_000));
        assert_eq!(presentaciones(&c, p, "2026-12-02 11:00:00").unwrap()[1].precio_centavos, Some(13_000));
    }

    #[test]
    fn rechaza_con_mensajes_claros_lo_repetido_o_mal_formado() {
        let mut c = base();
        let p = producto(&mut c, "A", "Aspirina", Some("111"));
        let q = producto(&mut c, "B", "Ibuprofeno", None);
        assert!(nueva_presentacion(&mut c, p, "Unidad", 1, 100, 1, T0).is_err()); // factor 1 es la base
        assert!(nueva_presentacion(&mut c, p, "Caja", 10, 0, 1, T0).is_err()); // precio cero
        nueva_presentacion(&mut c, p, "Caja", 10, 1000, 1, T0).unwrap();
        let rep = nueva_presentacion(&mut c, p, "caja", 20, 2000, 1, T0).unwrap_err();
        assert!(format!("{rep}").contains("ya tiene una presentación") || format!("{rep:?}").contains("ya tiene una presentación"));
        let base_q = presentaciones(&c, q, T1).unwrap()[0].presentacion_id;
        let e = nuevo_codigo_barras(&c, base_q, "111").unwrap_err();
        assert!(format!("{e:?}").contains("Aspirina (") || format!("{e}").contains("Aspirina ("));
        assert!(nuevo_codigo_barras(&c, base_q, "  ").is_err());
        nuevo_codigo_barras(&c, base_q, "333").unwrap();
    }
}
