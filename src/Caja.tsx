import { useCallback, useEffect, useState } from "react";
import { api, aCentavos, bs, mensajeDeError, type CierreTurno, type ResumenTurno } from "./api";

/** Resumen del turno, retiros y gastos, y cierre con arqueo. */
export default function Caja({ alIrAVenta }: { alIrAVenta?: () => void }) {
  const [r, setR] = useState<ResumenTurno | null | undefined>(undefined);
  const [tipo, setTipo] = useState<"INGRESO" | "RETIRO" | "GASTO">("RETIRO");
  const [monto, setMonto] = useState("");
  const [motivo, setMotivo] = useState("");
  const [contado, setContado] = useState("");
  const [obs, setObs] = useState("");
  const [cierre, setCierre] = useState<CierreTurno | null>(null);
  const [error, setError] = useState("");
  const [errorMov, setErrorMov] = useState("");

  const cargar = useCallback(() => api.resumenTurno().then(setR).catch((e) => setError(mensajeDeError(e))), []);
  useEffect(() => { cargar(); }, [cargar]);

  async function movimiento(e: React.FormEvent) {
    e.preventDefault();
    const c = aCentavos(monto);
    if (!c) return setErrorMov("Monto no válido");
    try { await api.registrarMovimientoCaja(tipo, c, motivo); setMonto(""); setMotivo(""); setErrorMov(""); await cargar(); }
    catch (err) { setErrorMov(mensajeDeError(err)); }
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
      <section className="panel angosto">
        <h2>Turno cerrado</h2>
        <p>Esperado en efectivo: {bs(cierre.esperadoCentavos)}</p>
        <p>Contado: {bs(cierre.contadoCentavos)}</p>
        <p className={d === 0 ? "exito" : "error"} role="status">
          {d === 0 ? "Caja cuadrada" : d < 0 ? `Faltante de ${bs(-d)}` : `Sobrante de ${bs(d)}`}
        </p>
        <button className="btn-primary" onClick={() => { setCierre(null); cargar(); }}>Volver a Caja</button>
      </section>
    );
  }
  if (r === undefined) return <p>Cargando…</p>;
  if (r === null) {
    return (
      <section className="panel angosto">
        <h2>Caja cerrada</h2>
        <p className="vacio">No hay un turno abierto. {alIrAVenta ? "Ábralo para registrar movimientos y hacer el arqueo." : "Pida a quien venda que abra un turno."}</p>
        {alIrAVenta && <button className="btn-primary" onClick={alIrAVenta}>Ir a abrir turno</button>}
      </section>
    );
  }

  return (
    <div className="dos">
      <section className="panel">
        <h2>Turno actual</h2>
        <p className="total grande">Efectivo esperado: {bs(r.esperadoEfectivoCentavos)}</p>
        <p className="monto">Apertura: {bs(r.aperturaCentavos)}</p>
        <p>{r.ventas} ventas por {bs(r.totalVentasCentavos)}</p>
        <ul>{r.porMedio.map((m) => <li key={m.medio}>{m.medio}: {bs(m.cobradoCentavos)}</li>)}</ul>
        <details>
          <summary>Retiro, gasto o ingreso</summary>
          <form onSubmit={movimiento} className="pila">
            <label>Tipo
              <select value={tipo} onChange={(e) => setTipo(e.target.value as typeof tipo)}>
                <option value="RETIRO">Retiro</option><option value="GASTO">Gasto</option><option value="INGRESO">Ingreso</option>
              </select>
            </label>
            <label>Monto (Bs)<input value={monto} onChange={(e) => setMonto(e.target.value)} inputMode="decimal" /></label>
            <label>Motivo<input value={motivo} onChange={(e) => setMotivo(e.target.value)} required /></label>
            {errorMov && <p className="error" role="alert">{errorMov}</p>}
            <button type="submit">Registrar movimiento</button>
          </form>
        </details>
      </section>
      <form className="panel" onSubmit={cerrar}>
        <h2>Cerrar turno</h2>
        <label>Efectivo contado (Bs)<input value={contado} onChange={(e) => setContado(e.target.value)} inputMode="decimal" required /></label>
        <label>Observación (obligatoria si hay diferencia)<input value={obs} onChange={(e) => setObs(e.target.value)} /></label>
        {error && <p className="error" role="alert">{error}</p>}
        <button type="submit" className="btn-primary">Cerrar turno</button>
      </form>
    </div>
  );
}
