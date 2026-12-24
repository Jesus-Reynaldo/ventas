//! Configuración de la farmacia (una fila), lista de preparación y asistente de primer arranque.

use super::auditoria::{self, Evento};
use super::{escritura, requerir_texto, seguridad};
use crate::error::{ErrorApp, Resultado};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFarmacia {
    pub nombre_comercial: String,
    pub direccion: Option<String>,
    pub ciudad: Option<String>,
    pub telefono: Option<String>,
    pub leyenda_ticket: Option<String>,
    pub ancho_ticket_mm: i64,
    pub ruta_respaldos: Option<String>,
    pub respaldos_conservar: i64,
    pub minutos_inactividad: i64,
    pub max_intentos_clave: i64,
    pub minutos_bloqueo_clave: i64,
    pub largo_minimo_clave: i64,
}

pub fn leer(c: &Connection) -> Resultado<ConfigFarmacia> {
    Ok(c.query_row(
        "SELECT nombre_comercial, direccion, ciudad, telefono, leyenda_ticket, ancho_ticket_mm, ruta_respaldos,
                respaldos_conservar, minutos_inactividad, max_intentos_clave, minutos_bloqueo_clave, largo_minimo_clave
         FROM config_farmacia WHERE id = 1",
        [],
        |f| Ok(ConfigFarmacia { nombre_comercial: f.get(0)?, direccion: f.get(1)?, ciudad: f.get(2)?, telefono: f.get(3)?,
                                 leyenda_ticket: f.get(4)?, ancho_ticket_mm: f.get(5)?, ruta_respaldos: f.get(6)?,
                                 respaldos_conservar: f.get(7)?, minutos_inactividad: f.get(8)?, max_intentos_clave: f.get(9)?,
                                 minutos_bloqueo_clave: f.get(10)?, largo_minimo_clave: f.get(11)? }),
    )?)
}

fn vacio_a_none(s: &Option<String>) -> Option<String> {
    s.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(String::from)
}

/// Comprueba que la carpeta de respaldos exista o se pueda crear y que se pueda escribir en ella.
fn probar_carpeta(ruta: &str) -> Resultado<()> {
    let dir = std::path::Path::new(ruta);
    std::fs::create_dir_all(dir).map_err(|e| ErrorApp::Validacion(format!("No se puede usar la carpeta de respaldos: {e}")))?;
    let prueba = dir.join(".ventas-prueba");
    std::fs::write(&prueba, b"ok").map_err(|e| ErrorApp::Validacion(format!("No se puede escribir en la carpeta de respaldos: {e}")))?;
    let _ = std::fs::remove_file(prueba);
    Ok(())
}

pub fn guardar(c: &mut Connection, actor_id: i64, nueva: &ConfigFarmacia, ahora: &str) -> Resultado<()> {
    requerir_texto(&nueva.nombre_comercial, "El nombre de la farmacia")?;
    let ruta = vacio_a_none(&nueva.ruta_respaldos);
    if let Some(r) = &ruta {
        probar_carpeta(r)?;
    }
    let tx = escritura(c)?;
    let antes = leer(&tx)?;
    tx.execute(
        "UPDATE config_farmacia SET nombre_comercial=?, direccion=?, ciudad=?, telefono=?, leyenda_ticket=?, ancho_ticket_mm=?,
                ruta_respaldos=?, respaldos_conservar=?, minutos_inactividad=?, max_intentos_clave=?, minutos_bloqueo_clave=?,
                largo_minimo_clave=? WHERE id = 1",
        params![nueva.nombre_comercial.trim(), vacio_a_none(&nueva.direccion), vacio_a_none(&nueva.ciudad), vacio_a_none(&nueva.telefono),
                vacio_a_none(&nueva.leyenda_ticket), nueva.ancho_ticket_mm, ruta, nueva.respaldos_conservar, nueva.minutos_inactividad,
                nueva.max_intentos_clave, nueva.minutos_bloqueo_clave, nueva.largo_minimo_clave],
    )?;
    let despues = leer(&tx)?;
    // Solo se audita lo que cambió, con su valor anterior y el nuevo.
    let (a, d) = (serde_json::to_value(&antes).unwrap(), serde_json::to_value(&despues).unwrap());
    let mut cambios = Map::new();
    for (k, v) in d.as_object().unwrap() {
        if a[k] != *v {
            cambios.insert(k.clone(), json!({ "antes": a[k], "despues": v }));
        }
    }
    if !cambios.is_empty() {
        auditoria::registrar(&tx, &Evento::nuevo(Some(actor_id), "CONFIG_FARMACIA_CAMBIADA").entidad("config_farmacia", 1).detalle(Value::Object(cambios)), ahora)?;
    }
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Problema {
    pub problema: String,
    pub nivel: String,
}

pub fn preparacion(c: &Connection) -> Resultado<Vec<Problema>> {
    let mut st = c.prepare("SELECT problema, nivel FROM v_preparacion")?;
    let v = st.query_map([], |f| Ok(Problema { problema: f.get(0)?, nivel: f.get(1)? }))?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Mientras no haya un administrador con contraseña, la aplicación solo muestra el asistente.
pub fn requiere_asistente(c: &Connection) -> Resultado<bool> {
    Ok(c.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM usuario WHERE rol='ADMINISTRADOR' AND activo=1 AND clave_hash IS NOT NULL AND login IS NOT NULL)",
        [],
        |f| f.get(0),
    )?)
}

pub struct DatosAsistente<'a> {
    pub nombre_administrador: &'a str,
    pub login: &'a str,
    pub clave: &'a str,
    pub nombre_farmacia: &'a str,
    pub direccion: Option<&'a str>,
    pub ciudad: Option<&'a str>,
    pub telefono: Option<&'a str>,
}

/// Primer arranque: fija el administrador y los datos de la farmacia. Solo funciona mientras no
/// exista un administrador con contraseña; después hay que iniciar sesión.
pub fn asistente_inicial(c: &mut Connection, d: &DatosAsistente, ahora: &str) -> Resultado<i64> {
    if !requiere_asistente(c)? {
        return Err(ErrorApp::Validacion("La instalación ya está configurada: inicie sesión".into()));
    }
    requerir_texto(d.nombre_administrador, "El nombre del administrador")?;
    requerir_texto(d.login, "El usuario")?;
    requerir_texto(d.nombre_farmacia, "El nombre de la farmacia")?;
    seguridad::validar_clave_nueva(c, d.clave)?;
    let hash = seguridad::hash_clave(d.clave)?;
    let tx = escritura(c)?;
    let id = match tx.query_row("SELECT id FROM usuario ORDER BY id LIMIT 1", [], |f| f.get::<_, i64>(0)).optional()? {
        Some(id) => {
            tx.execute(
                "UPDATE usuario SET nombre=?, login=?, rol='ADMINISTRADOR', clave_hash=?, debe_cambiar_clave=0, activo=1 WHERE id=?",
                params![d.nombre_administrador.trim(), d.login.trim(), hash, id],
            )?;
            id
        }
        None => {
            tx.execute(
                "INSERT INTO usuario(nombre,login,rol,clave_hash) VALUES (?,?,'ADMINISTRADOR',?)",
                params![d.nombre_administrador.trim(), d.login.trim(), hash],
            )?;
            tx.last_insert_rowid()
        }
    };
    tx.execute(
        "UPDATE config_farmacia SET configurada=1, nombre_comercial=?, direccion=?, ciudad=?, telefono=? WHERE id=1",
        params![d.nombre_farmacia.trim(), d.direccion.map(str::trim).filter(|s| !s.is_empty()), d.ciudad.map(str::trim).filter(|s| !s.is_empty()),
                d.telefono.map(str::trim).filter(|s| !s.is_empty())],
    )?;
    auditoria::registrar(&tx, &Evento::nuevo(Some(id), "INSTALACION_CONFIGURADA").entidad("usuario", id).detalle(json!({ "farmacia": d.nombre_farmacia.trim() })), ahora)?;
    tx.commit()?;
    Ok(id)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::aplicacion::seguridad::pruebas_apoyo::{base, crear_usuario};

    const T: &str = "2026-12-01 15:00:00";

    fn datos<'a>(clave: &'a str) -> DatosAsistente<'a> {
        DatosAsistente { nombre_administrador: "Dueño", login: "dueno", clave, nombre_farmacia: "Farmacia Sol",
                         direccion: Some("Av. Principal 1"), ciudad: Some("La Paz"), telefono: None }
    }

    #[test]
    fn instalacion_nueva_requiere_asistente_y_luego_queda_lista() {
        let mut c = base();
        assert!(requiere_asistente(&c).unwrap());
        let ni = |p: &Vec<Problema>, x: &str| p.iter().any(|f| f.problema == x);
        assert!(ni(&preparacion(&c).unwrap(), "SIN_ADMINISTRADOR_CON_CLAVE") && ni(&preparacion(&c).unwrap(), "FARMACIA_SIN_CONFIGURAR"));
        assert_eq!(asistente_inicial(&mut c, &datos("123"), T).unwrap_err().codigo(), "VALIDACION", "clave corta");
        let id = asistente_inicial(&mut c, &datos("clave-dueno"), T).unwrap();
        assert!(!requiere_asistente(&c).unwrap());
        let errores: Vec<_> = preparacion(&c).unwrap().into_iter().filter(|p| p.nivel == "ERROR").collect();
        assert!(errores.is_empty(), "{errores:?}");
        let u = seguridad::iniciar_sesion(&mut c, "DUENO", "clave-dueno", T).unwrap();
        assert_eq!((u.id, u.rol.as_str(), u.debe_cambiar_clave), (id, "ADMINISTRADOR", false));
        assert!(u.permisos.contains("usuarios.gestionar"));
        assert_eq!(leer(&c).unwrap().nombre_comercial, "Farmacia Sol");
    }

    #[test]
    fn el_asistente_no_se_puede_repetir_ni_reasignar_el_administrador() {
        let mut c = base();
        asistente_inicial(&mut c, &datos("clave-dueno"), T).unwrap();
        assert_eq!(asistente_inicial(&mut c, &datos("otra-clave"), T).unwrap_err().codigo(), "VALIDACION");
        assert!(seguridad::iniciar_sesion(&mut c, "dueno", "clave-dueno", T).is_ok());
    }

    #[test]
    fn guardar_valida_audita_solo_lo_que_cambia_y_prueba_la_carpeta() {
        let mut c = base();
        crear_usuario(&c, 2, "admin", "ADMINISTRADOR", "clave-admin");
        let mut cfg = leer(&c).unwrap();
        cfg.nombre_comercial = "Farmacia Luna".into();
        cfg.ancho_ticket_mm = 58;
        guardar(&mut c, 2, &cfg, T).unwrap();
        assert_eq!(leer(&c).unwrap().ancho_ticket_mm, 58);
        let d: String = c.query_row("SELECT detalle FROM auditoria WHERE accion='CONFIG_FARMACIA_CAMBIADA'", [], |f| f.get(0)).unwrap();
        let d: Value = serde_json::from_str(&d).unwrap();
        assert_eq!(d.as_object().unwrap().len(), 2);
        assert_eq!(d["anchoTicketMm"], json!({"antes": 80, "despues": 58}));
        // Sin cambios no se audita.
        let igual = leer(&c).unwrap();
        guardar(&mut c, 2, &igual, T).unwrap();
        let n: i64 = c.query_row("SELECT count(*) FROM auditoria WHERE accion='CONFIG_FARMACIA_CAMBIADA'", [], |f| f.get(0)).unwrap();
        assert_eq!(n, 1);

        cfg.ancho_ticket_mm = 70;
        assert!(guardar(&mut c, 2, &cfg, T).is_err());
        cfg.ancho_ticket_mm = 80;
        cfg.nombre_comercial = "  ".into();
        assert_eq!(guardar(&mut c, 2, &cfg, T).unwrap_err().codigo(), "VALIDACION");
        cfg.nombre_comercial = "X".into();
        // Una ruta que cuelga de un archivo no se puede crear en ningún sistema (y no deja carpetas sueltas).
        let archivo = std::env::temp_dir().join(format!("ventas-cfg-archivo-{}", std::process::id()));
        std::fs::write(&archivo, b"x").unwrap();
        cfg.ruta_respaldos = Some(archivo.join("respaldos").to_string_lossy().into_owned());
        assert_eq!(guardar(&mut c, 2, &cfg, T).unwrap_err().codigo(), "VALIDACION");
        let _ = std::fs::remove_file(&archivo);
        let dir = std::env::temp_dir().join(format!("ventas-cfg-{}", std::process::id()));
        cfg.ruta_respaldos = Some(dir.to_string_lossy().into_owned());
        guardar(&mut c, 2, &cfg, T).unwrap();
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(dir);
    }
}
