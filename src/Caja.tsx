import { useCallback, useEffect, useState } from "react";
import { api, aCentavos, bs, mensajeDeError, type CierreTurno, type ResumenTurno } from "./api";

/** Resumen del turno, retiros y gastos, y cierre con arqueo. */
export default function Caja() {
  const [r, setR] = useState<ResumenTurno | null | undefined>(undefined);
  const [tipo, setTipo] = useState<"INGRESO" | "RETIRO" | "GASTO">("RETIRO");
  const [monto, setMonto] = useState("");
  const [motivo, setMotivo] = useState("");
  const [contado, setContado] = useState("");
  const [obs, setObs] = useState("");
  const [cierre, setCierre] = useState<CierreTurno | null>(null);
  const [error, setError] = useState("");

  const cargar = useCallback(() => api.resumenTurno().then(setR).catch((e) => setError(mensajeDeError(e))), []);
  useEffect(() => { cargar(); }, [cargar]);

  async function movimiento(e: React.FormEvent) {
    e.preventDefault();
    const c = aCentavos(monto);
    if (!c) return setError("Monto no válido");
    try { await api.registrarMovimientoCaja(tipo, c, motivo); setMonto(""); setMotivo(""); setError(""); await cargar(); }
    catch (err) { setError(mensajeDeError(err)); }
  }

  async function cerrar(e: React.FormEvent) {
    e.preventDefault();
    const c = aCentavos(contado);
    if (c === null) return setError("Efectivo contado no válido");
    if (!window.confirm("¿Cerrar el turno? No se puede reabrir.")) return;
    try { setCierre(await api.cerrarTurno(c, obs || undefined)); setError(""); await cargar(); }
    catch (err) { setError(mensajeDeError(err)); }
  }

  if (cierre) {
    const d = cierre.diferenciaCentavos;
    return (
      <section className="panel">
        <h2>Turno cerrado</h2>
        <p>Esperado en efectivo: {bs(cierre.esperadoCentavos)}</p>
        <p>Contado: {bs(cierre.contadoCentavos)}</p>
        <p className={d === 0 ? "exito" : "error"}>
          {d === 0 ? "Caja cuadrada" : d < 0 ? `Faltante de ${bs(-d)}` : `Sobrante de ${bs(d)}`}
        </p>
        <button onClick={() => { setCierre(null); cargar(); }}>Aceptar</button>
      </section>
    );
  }
  if (r === undefined) return <p>Cargando…</p>;
  if (r === null) return <section className="panel"><p>No hay un turno abierto. Ábralo desde la pestaña Venta.</p></section>;

  return (
    <div className="venta">
      <section className="panel">
        <h2>Turno actual</h2>
        <p>Apertura: {bs(r.aperturaCentavos)}</p>
        <p>{r.ventas} ventas por {bs(r.totalVentasCentavos)}</p>
        <ul>{r.porMedio.map((m) => <li key={m.medio}>{m.medio}: {bs(m.cobradoCentavos)}</li>)}</ul>
        <p className="total">Efectivo esperado: {bs(r.esperadoEfectivoCentavos)}</p>
        <form onSubmit={movimiento} className="panel" style={{ padding: 0 }}>
          <h3>Retiro, gasto o ingreso</h3>
          <select value={tipo} onChange={(e) => setTipo(e.target.value as typeof tipo)}>
            <option value="RETIRO">Retiro</option><option value="GASTO">Gasto</option><option value="INGRESO">Ingreso</option>
          </select>
          <input placeholder="Monto (Bs)" value={monto} onChange={(e) => setMonto(e.target.value)} inputMode="decimal" />
          <input placeholder="Motivo" value={motivo} onChange={(e) => setMotivo(e.target.value)} required />
          <button type="submit">Registrar</button>
        </form>
      </section>
      <form className="panel" onSubmit={cerrar}>
        <h2>Cerrar turno</h2>
        <label>Efectivo contado (Bs)<input value={contado} onChange={(e) => setContado(e.target.value)} inputMode="decimal" required /></label>
        <label>Observación (obligatoria si hay diferencia)<input value={obs} onChange={(e) => setObs(e.target.value)} /></label>
        <button type="submit" className="cobrar">Cerrar turno</button>
      </form>
      {error && <p className="error">{error}</p>}
    </div>
  );
}
