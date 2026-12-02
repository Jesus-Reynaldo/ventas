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

export default function Configuracion({ yo }: { yo: UsuarioSesion }) {
  const [cfg, setCfg] = useState<ConfigFarmacia | null>(null);
  const [problemas, setProblemas] = useState<Problema[]>([]);
  const [error, setError] = useState("");
  const [aviso, setAviso] = useState("");
  const puedeRespaldar = yo.permisos.includes("respaldo.ver");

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
    if (fuera) { setError(`${fuera.texto}: valor fuera de rango`); return; }
    try { await api.guardarConfig(cfg); setAviso("Configuración guardada"); cargar(); }
    catch (err) { setError(mensajeDeError(err)); }
  }

  async function respaldar() {
    setError(""); setAviso("");
    try {
      const ruta = await api.respaldarAhora();
      setAviso(ruta ? `Respaldo creado: ${ruta}` : "Ya existe un respaldo de hoy");
    } catch (err) { setError(mensajeDeError(err)); }
  }

  return (
    <div className="venta">
      <form className="panel" onSubmit={guardar}>
        <h2>Farmacia</h2>
        <label>Nombre comercial<input {...texto("nombreComercial")} /></label>
        <label>Dirección<input {...texto("direccion")} /></label>
        <label>Ciudad<input {...texto("ciudad")} /></label>
        <label>Teléfono<input {...texto("telefono")} /></label>
        <h3>Ticket</h3>
        <label>Ancho del papel
          <select value={cfg.anchoTicketMm} onChange={(e) => setCfg({ ...cfg, anchoTicketMm: Number(e.target.value) })}>
            <option value={80}>80 mm</option>
            <option value={58}>58 mm</option>
          </select>
        </label>
        <label>Leyenda al pie<input {...texto("leyendaTicket")} /></label>
        <h3>Respaldos</h3>
        <label>Carpeta de respaldos (vacía = la carpeta de datos de la aplicación)<input {...texto("rutaRespaldos")} placeholder="Por ejemplo E:\respaldos" /></label>
        <h3>Seguridad</h3>
        {NUMEROS.map((n) => (
          <label key={n.clave}>{n.texto}{n.ayuda ? ` (${n.ayuda.toLowerCase()})` : ""}
            <input
              type="number" min={n.min} max={n.max} value={cfg[n.clave] as number}
              onChange={(e) => setCfg({ ...cfg, [n.clave]: e.target.valueAsNumber })}
            />
          </label>
        ))}
        {error && <p className="error">{error}</p>}
        {aviso && <p className="exito">{aviso}</p>}
        <button className="cobrar" disabled={!cfg.nombreComercial.trim()}>Guardar</button>
      </form>
      <section className="panel">
        <h2>Estado de la instalación</h2>
        {problemas.length === 0
          ? <p className="exito">Todo listo para vender.</p>
          : (
            <ul>
              {problemas.map((p) => (
                <li key={p.problema} className={p.nivel === "ERROR" ? "error" : undefined}>
                  {p.nivel === "ERROR" ? "Error: " : "Aviso: "}{TEXTO_PROBLEMA[p.problema] ?? p.problema}
                </li>
              ))}
            </ul>
          )}
        {puedeRespaldar && <button onClick={respaldar}>Respaldar ahora</button>}
      </section>
    </div>
  );
}
