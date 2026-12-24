import { useCallback, useEffect, useState, type FormEvent } from "react";
import { api, mensajeDeError, type ConfigFarmacia, type Problema, type UsuarioSesion } from "./api";

const TEXTO_PROBLEMA: Record<string, string> = {
  SIN_ADMINISTRADOR_CON_CLAVE: "No hay un administrador activo con contraseña",
  FARMACIA_SIN_CONFIGURAR: "Falta completar la configuración de la farmacia",
  SIN_PUNTO_DE_VENTA: "No hay un punto de venta activo",
  SIN_UBICACION_DE_VENTA: "No hay una ubicación de venta activa",
  SIN_CONFIGURACION_FISCAL: "Falta la configuración fiscal (necesaria para facturar)",
  SIN_REGENTE_ACTIVO: "No hay un regente farmacéutico activo (necesario para controlados y recetas)",
  SIN_TOPES_DE_DESCUENTO: "Ningún rol tiene tope de descuento para autorizar descuentos manuales",
};

/** Campos numéricos del formulario, con los mismos límites que la base (007). */
const NUMEROS: { clave: keyof ConfigFarmacia; texto: string; min: number; max?: number; ayuda?: string }[] = [
  { clave: "respaldosConservar", texto: "Respaldos a conservar", min: 7, ayuda: "Mínimo 7" },
  { clave: "minutosInactividad", texto: "Minutos de inactividad para cerrar la sesión", min: 1, max: 480 },
  { clave: "maxIntentosClave", texto: "Intentos de contraseña antes de bloquear", min: 3, max: 20 },
  { clave: "minutosBloqueoClave", texto: "Minutos de bloqueo", min: 1, max: 1440 },
  { clave: "largoMinimoClave", texto: "Largo mínimo de contraseña", min: 4, max: 64 },
];

/** Avisos que se relacionan con las cuentas de usuario. */
const DE_USUARIOS = ["SIN_ADMINISTRADOR_CON_CLAVE", "SIN_REGENTE_ACTIVO", "SIN_TOPES_DE_DESCUENTO"];

export default function Configuracion({ yo, alIrAUsuarios }: { yo: UsuarioSesion; alIrAUsuarios?: () => void }) {
  const [cfg, setCfg] = useState<ConfigFarmacia | null>(null);
  const [problemas, setProblemas] = useState<Problema[]>([]);
  const [error, setError] = useState("");
  const [aviso, setAviso] = useState("");
  const puedeRespaldar = yo.permisos.includes("respaldo.ver");
  const [respaldo, setRespaldo] = useState<{ tipo: "exito" | "error"; texto: string } | null>(null);
  const [seguridadAbierta, setSeguridadAbierta] = useState(false);

  const cargar = useCallback(() => {
    Promise.all([api.leerConfig(), api.preparacion()])
      .then(([c, p]) => { setCfg(c); setProblemas(p); })
      .catch((e) => setError(mensajeDeError(e)));
  }, []);
  useEffect(cargar, [cargar]);

  if (!cfg) return error ? <p className="error">{error}</p> : <p className="vacio">Cargando…</p>;

  const texto = (k: "nombreComercial" | "direccion" | "ciudad" | "telefono" | "leyendaTicket" | "rutaRespaldos") => ({
    value: cfg[k] ?? "",
    onChange: (e: { target: { value: string } }) => setCfg({ ...cfg, [k]: e.target.value }),
  });

  async function guardar(e: FormEvent) {
    e.preventDefault();
    if (!cfg) return;
    setError(""); setAviso("");
    const fuera = NUMEROS.find((n) => {
      const v = cfg[n.clave] as number;
      return !Number.isInteger(v) || v < n.min || (n.max !== undefined && v > n.max);
    });
    if (fuera) { setSeguridadAbierta(true); setError(`${fuera.texto}: debe estar entre ${fuera.min} y ${fuera.max ?? "más"}`); return; }
    try { await api.guardarConfig(cfg); setAviso("Configuración guardada"); cargar(); }
    catch (err) { setError(mensajeDeError(err)); }
  }

  async function respaldar() {
    setRespaldo(null);
    try {
      const ruta = await api.respaldarAhora();
      setRespaldo({ tipo: "exito", texto: ruta ? `Respaldo creado: ${ruta}` : "Ya existe un respaldo de hoy" });
    } catch (err) { setRespaldo({ tipo: "error", texto: mensajeDeError(err) }); }
  }

  return (
    <div className="pila formulario-legible">
      <section className="panel">
        <h2>Estado de la instalación</h2>
        {problemas.length === 0
          ? <p className="exito">Todo listo para vender.</p>
          : (
            <ul className="problemas">
              {problemas.map((p) => (
                <li key={p.problema} className={p.nivel === "ERROR" ? "error" : "aviso-texto"}>
                  <span>{p.nivel === "ERROR" ? "✕ Error: " : "⚠ Aviso: "}{TEXTO_PROBLEMA[p.problema] ?? p.problema}</span>
                  {alIrAUsuarios && DE_USUARIOS.includes(p.problema) && <button type="button" className="btn-secondary btn-sm" onClick={alIrAUsuarios}>Ir a Usuarios →</button>}
                </li>
              ))}
            </ul>
          )}
      </section>
      <form className="panel" onSubmit={guardar}>
        <h2>Farmacia</h2>
        <div className="dos-campos">
        <label>Nombre comercial<input {...texto("nombreComercial")} /></label>
        <label>Dirección<input {...texto("direccion")} /></label>
        <label>Ciudad<input {...texto("ciudad")} /></label>
        <label>Teléfono<input {...texto("telefono")} /></label>
        </div>
        <h3>Ticket</h3>
        <div className="dos-campos">
        <label>Ancho del papel
          <select value={cfg.anchoTicketMm} onChange={(e) => setCfg({ ...cfg, anchoTicketMm: Number(e.target.value) })}>
            <option value={80}>80 mm</option>
            <option value={58}>58 mm</option>
          </select>
        </label>
        <label>Leyenda al pie<input {...texto("leyendaTicket")} /></label>
        </div>
        <h3>Respaldos</h3>
        <div className="campo-con-boton">
          <label>Carpeta de respaldos (vacía = la carpeta de datos de la aplicación)<input {...texto("rutaRespaldos")} placeholder="Por ejemplo E:\respaldos" /></label>
          {puedeRespaldar && <button type="button" className="btn-secondary" onClick={respaldar}>Respaldar ahora</button>}
        </div>
        {respaldo && <p className={respaldo.tipo} role={respaldo.tipo === "error" ? "alert" : "status"}>{respaldo.texto}</p>}
        <details open={seguridadAbierta} onToggle={(e) => setSeguridadAbierta(e.currentTarget.open)}>
          <summary>Seguridad</summary>
          <div className="dos-campos">
        {NUMEROS.map((n) => (
          <label key={n.clave}>{n.texto}{n.ayuda ? ` (${n.ayuda.toLowerCase()})` : ""}
            <input
              type="number" min={n.min} max={n.max} value={cfg[n.clave] as number}
              onChange={(e) => setCfg({ ...cfg, [n.clave]: e.target.valueAsNumber })}
            />
          </label>
        ))}
          </div>
        </details>
        {error && <p className="error" role="alert">{error}</p>}
        {aviso && <p className="exito" role="status">{aviso}</p>}
        <div className="acciones"><button className="btn-primary" disabled={!cfg.nombreComercial.trim()}>Guardar</button></div>
      </form>
    </div>
  );
}
