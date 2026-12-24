//! Errores tipados de la aplicación.
//!
//! Cada error tiene un código estable (`codigo`) y un mensaje en español. El frontend decide por
//! el código y nunca interpreta texto de SQLite. Los mensajes de los triggers del esquema
//! (`RAISE(ABORT, ...)`) ya están en español y describen una regla de negocio, por eso se
//! conservan en `Regla`; el resto de errores de SQLite se traduce a un mensaje genérico y el
//! detalle técnico queda solo en `detalle`, que no se envía al frontend.

use rusqlite::ffi;
use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

pub type Resultado<T> = Result<T, ErrorApp>;

#[derive(Debug, thiserror::Error)]
pub enum ErrorApp {
    /// Una regla de negocio del esquema (trigger) rechazó la operación. El mensaje es de la regla.
    #[error("{0}")]
    Regla(String),

    /// Un CHECK, NOT NULL o tipo de dato no permitió el valor.
    #[error("Dato no válido: {detalle}")]
    DatoInvalido { detalle: String },

    /// Violación de UNIQUE o PRIMARY KEY.
    #[error("El registro ya existe: {detalle}")]
    Duplicado { detalle: String },

    /// Clave foránea: se referencia algo que no existe o se borra algo en uso.
    #[error("Referencia inválida: {detalle}")]
    Referencia { detalle: String },

    /// La entrada del usuario no es válida (cantidad cero, lista vacía, pagos que no cubren, etc.).
    #[error("{0}")]
    Validacion(String),

    #[error("No se encontró: {0}")]
    NoEncontrado(String),

    /// No alcanza el stock vendible de `producto`; faltan `faltan` unidades base.
    #[error("Stock insuficiente de {producto}: faltan {faltan} unidades")]
    StockInsuficiente { producto: String, faltan: i64 },

    /// Caso que el diseño prevé pero que todavía no está programado (por ejemplo, recetas).
    #[error("{0}")]
    NoSoportado(String),

    /// `v_venta_descuadre` devolvió filas: la transacción se deshizo.
    #[error("La venta no cuadra: {}", .0.join(", "))]
    Descuadre(Vec<String>),

    #[error("Usuario o contraseña incorrectos")]
    CredencialesInvalidas,

    #[error("Usuario bloqueado por intentos fallidos; intente de nuevo en {minutos} minuto(s)")]
    UsuarioBloqueado { minutos: i64 },

    #[error("Inicie sesión para continuar")]
    NoAutenticado,

    #[error("Debe cambiar su contraseña antes de continuar")]
    ClavePorCambiar,

    #[error("La sesión se cerró por inactividad")]
    SesionExpirada,

    #[error("No tiene permiso para esta acción ({permiso})")]
    SinPermiso { permiso: String },

    /// La base está ocupada por otra escritura y no se liberó a tiempo.
    #[error("La base de datos está ocupada; intente de nuevo")]
    Ocupada,

    /// La migración `version` falló; la base queda en la versión anterior.
    #[error("Falló la migración {version} ({nombre}): {detalle}")]
    Migracion {
        version: u32,
        nombre: &'static str,
        detalle: String,
    },

    /// La base tiene una versión más nueva que esta aplicación.
    #[error("La base de datos es de una versión más nueva ({en_base}) que la aplicación ({soportada})")]
    BaseMasNueva { en_base: u32, soportada: u32 },

    #[error("Error de archivo: {0}")]
    Archivo(#[from] std::io::Error),

    #[error("Error de respaldo: {0}")]
    Respaldo(String),

    #[error("Error interno de base de datos: {0}")]
    Bd(String),
}

impl ErrorApp {
    /// Código estable para el frontend.
    pub fn codigo(&self) -> &'static str {
        match self {
            Self::Regla(_) => "REGLA_NEGOCIO",
            Self::DatoInvalido { .. } => "DATO_INVALIDO",
            Self::Duplicado { .. } => "DUPLICADO",
            Self::Referencia { .. } => "REFERENCIA_INVALIDA",
            Self::Validacion(_) => "VALIDACION",
            Self::NoEncontrado(_) => "NO_ENCONTRADO",
            Self::StockInsuficiente { .. } => "STOCK_INSUFICIENTE",
            Self::NoSoportado(_) => "NO_SOPORTADO",
            Self::Descuadre(_) => "DESCUADRE",
            Self::CredencialesInvalidas => "CREDENCIALES_INVALIDAS",
            Self::UsuarioBloqueado { .. } => "USUARIO_BLOQUEADO",
            Self::NoAutenticado => "NO_AUTENTICADO",
            Self::SesionExpirada => "SESION_EXPIRADA",
            Self::ClavePorCambiar => "CLAVE_POR_CAMBIAR",
            Self::SinPermiso { .. } => "SIN_PERMISO",
            Self::Ocupada => "BD_OCUPADA",
            Self::Migracion { .. } => "MIGRACION_FALLIDA",
            Self::BaseMasNueva { .. } => "BD_MAS_NUEVA",
            Self::Archivo(_) => "ARCHIVO",
            Self::Respaldo(_) => "RESPALDO",
            Self::Bd(_) => "BD_INTERNO",
        }
    }

    /// Mensaje seguro para mostrar al usuario (sin texto técnico de SQLite).
    pub fn mensaje(&self) -> String {
        match self {
            Self::Regla(m) => m.clone(),
            Self::DatoInvalido { .. } => "Algún dato no cumple las reglas permitidas".into(),
            Self::Duplicado { .. } => "Ya existe un registro con esos datos".into(),
            Self::Referencia { .. } => "El registro se relaciona con otro que no existe o está en uso".into(),
            Self::Validacion(_) | Self::NoEncontrado(_) | Self::StockInsuficiente { .. } | Self::NoSoportado(_) => {
                self.to_string()
            }
            Self::Descuadre(_) => "La operación no pasó la verificación de totales; no se registró".into(),
            Self::CredencialesInvalidas
            | Self::UsuarioBloqueado { .. }
            | Self::NoAutenticado
            | Self::SesionExpirada
            | Self::ClavePorCambiar
            | Self::SinPermiso { .. } => self.to_string(),
            Self::Ocupada => self.to_string(),
            Self::Migracion { .. } | Self::BaseMasNueva { .. } => self.to_string(),
            Self::Archivo(_) => "No se pudo leer o escribir un archivo".into(),
            Self::Respaldo(_) => "No se pudo crear el respaldo".into(),
            Self::Bd(_) => "Error interno de la base de datos".into(),
        }
    }
}

impl From<rusqlite::Error> for ErrorApp {
    fn from(e: rusqlite::Error) -> Self {
        let rusqlite::Error::SqliteFailure(fallo, msg) = &e else {
            return Self::Bd(e.to_string());
        };
        let detalle = msg.clone().unwrap_or_else(|| e.to_string());
        match fallo.extended_code {
            // RAISE(ABORT, 'texto') dentro de un trigger.
            ffi::SQLITE_CONSTRAINT_TRIGGER => Self::Regla(detalle),
            ffi::SQLITE_CONSTRAINT_UNIQUE | ffi::SQLITE_CONSTRAINT_PRIMARYKEY => {
                Self::Duplicado { detalle }
            }
            ffi::SQLITE_CONSTRAINT_FOREIGNKEY => Self::Referencia { detalle },
            ffi::SQLITE_CONSTRAINT_CHECK
            | ffi::SQLITE_CONSTRAINT_NOTNULL
            | ffi::SQLITE_CONSTRAINT_DATATYPE => Self::DatoInvalido { detalle },
            _ => match fallo.code {
                ffi::ErrorCode::DatabaseBusy | ffi::ErrorCode::DatabaseLocked => Self::Ocupada,
                ffi::ErrorCode::ConstraintViolation => Self::DatoInvalido { detalle },
                _ => Self::Bd(detalle),
            },
        }
    }
}

/// Lo que recibe el frontend: `{ codigo, mensaje }`. El detalle técnico no se envía.
impl Serialize for ErrorApp {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("ErrorApp", 2)?;
        st.serialize_field("codigo", self.codigo())?;
        st.serialize_field("mensaje", &self.mensaje())?;
        st.end()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use rusqlite::Connection;

    fn bd() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE p(id INTEGER PRIMARY KEY, n TEXT NOT NULL UNIQUE, c INTEGER CHECK (c >= 0));
             CREATE TABLE h(p_id INTEGER REFERENCES p(id));
             CREATE TRIGGER t BEFORE DELETE ON p BEGIN SELECT RAISE(ABORT, 'No se borra'); END;
             PRAGMA foreign_keys = ON;",
        )
        .unwrap();
        c
    }

    fn err(c: &Connection, sql: &str) -> ErrorApp {
        c.execute(sql, []).unwrap_err().into()
    }

    #[test]
    fn mapea_cada_tipo_de_restriccion() {
        let c = bd();
        c.execute("INSERT INTO p(id,n,c) VALUES (1,'a',0)", []).unwrap();
        assert_eq!(err(&c, "INSERT INTO p(n,c) VALUES ('a',0)").codigo(), "DUPLICADO");
        assert_eq!(err(&c, "INSERT INTO p(n,c) VALUES ('b',-1)").codigo(), "DATO_INVALIDO");
        assert_eq!(err(&c, "INSERT INTO p(n,c) VALUES (NULL,1)").codigo(), "DATO_INVALIDO");
        assert_eq!(err(&c, "INSERT INTO h(p_id) VALUES (99)").codigo(), "REFERENCIA_INVALIDA");
        let e = err(&c, "DELETE FROM p WHERE id=1");
        assert_eq!(e.codigo(), "REGLA_NEGOCIO");
        assert_eq!(e.mensaje(), "No se borra");
    }

    #[test]
    fn el_frontend_no_recibe_texto_de_sqlite() {
        let c = bd();
        let e = err(&c, "INSERT INTO p(n,c) VALUES ('b',-1)");
        let json = serde_json::to_value(&e).unwrap();
        assert_eq!(json["codigo"], "DATO_INVALIDO");
        assert!(!json["mensaje"].as_str().unwrap().contains("CHECK"));
        assert_eq!(json.as_object().unwrap().len(), 2);
    }
}
