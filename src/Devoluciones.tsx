import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { Maestro } from "./ui";
import { api, bs, mensajeDeError, type DetalleVenta, type FilaUbicacion, type FilaVentaDia, type MedioPago, type PendienteRevision, type UsuarioSesion } from "./api";

function hoyLocal(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** La base guarda UTC (`AAAA-MM-DD HH:MM:SS`); se muestra la hora local de la PC. */
function hora(utc: string): string {
  return new Date(utc.replace(" ", "T") + "Z").toLocaleTimeString("es-BO", { hour: "2-digit", minute: "2-digit" });
}

export default function Devoluciones({ yo }: { yo: UsuarioSesion }) {
  const puedeAnular = yo.permisos.includes("venta.anular");
  const puedeRevisar = yo.permisos.includes("stock.ajustar");
  const [fecha, setFecha] = useState(hoyLocal());
  const [ventas, setVentas] = useState<FilaVentaDia[]>([]);
  const [medios, setMedios] = useState<MedioPago[]>([]);
  const [elegida, setElegida] = useState<number | null>(null);
  const [error, setError] = useState("");
  const [aviso, setAviso] = useState("");

  const cargar = useCallback(() => {
    api.listarVentasDia(fecha).then(setVentas).catch((e) => setError(mensajeDeError(e)));
  }, [fecha]);
  useEffect(cargar, [cargar]);
  useEffect(() => { api.mediosDePago().then(setMedios).catch(() => {}); }, []);

  const [sub, setSub] = useState<"ventas" | "revisar">("ventas");
  const [pendientes, setPendientes] = useState<PendienteRevision[]>([]);
  const [errorPend, setErrorPend] = useState("");
  const cargarPendientes = useCallback(() => {
    if (puedeRevisar) api.pendientesDevolucion().then(setPendientes).catch((e) => setErrorPend(mensajeDeError(e)));
  }, [puedeRevisar]);
  useEffect(cargarPendientes, [cargarPendientes]);

  return (
    <>
      {puedeRevisar && (
        <div className="subtabs">
          <button aria-pressed={sub === "ventas"} onClick={() => setSub("ventas")}>Ventas del día</button>
          <button aria-pressed={sub === "revisar"} onClick={() => setSub("revisar")}>Por revisar ({pendientes.length})</button>
        </div>
      )}
      {sub === "revisar" ? (
        <section className="panel">
          {errorPend && <p className="error" role="alert">{errorPend}</p>}
          <PorRevisar filas={pendientes} cargar={cargarPendientes} />
        </section>
      ) : (
        <Maestro
          hayDetalle={elegida !== null}
          alVolver={() => setElegida(null)}
          lista={
            <section className="panel">
              <h2>Ventas del día</h2>
              <label>Fecha<input type="date" value={fecha} max={hoyLocal()} onChange={(e) => { setFecha(e.target.value); setElegida(null); }} /></label>
              {error && <p className="error" role="alert">{error}</p>}
              {aviso && <p className="exito" role="status">{aviso}</p>}
              {ventas.length === 0 ? <p className="vacio">No hay ventas ese día. Pruebe con otra fecha.</p> : (
                <ul className="resultados">
                  {ventas.map((v) => (
                    <li key={v.ventaId}>
                      <button className={elegida === v.ventaId ? "activo" : ""} onClick={() => { setElegida(v.ventaId); setError(""); setAviso(""); }}>
                        <span>N.º {v.numero} · {hora(v.fechaHora)} · {v.usuario}</span>
                        <span className="monto">{bs(v.totalCentavos)}</span>
                        <small>
                          {v.estado === "ANULADA" ? <span className="badge danger">Anulada</span> : v.devueltoCentavos > 0 ? <span className="badge warning">Devuelto {bs(v.devueltoCentavos)}</span> : "Completada"}
                        </small>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          }
          detalle={elegida === null
            ? <section className="panel"><p className="vacio">Elija una venta para devolver o anular.</p></section>
            : <Operacion key={elegida} ventaId={elegida} medios={medios} puedeAnular={puedeAnular} alTerminar={(t) => { setAviso(t); cargar(); cargarPendientes(); }} />}
        />
      )}
    </>
  );
}

function Operacion({ ventaId, medios, puedeAnular, alTerminar }: { ventaId: number; medios: MedioPago[]; puedeAnular: boolean; alTerminar: (texto: string) => void }) {
  const [d, setD] = useState<DetalleVenta | null>(null);
  const [cantidades, setCantidades] = useState<Record<number, string>>({});
  const [motivo, setMotivo] = useState("");
  const [medioId, setMedioId] = useState<number>(0);
  const [referencia, setReferencia] = useState("");
  const [error, setError] = useState("");
  const [ocupado, setOcupado] = useState(false);
  const clave = useRef(crypto.randomUUID());

  const cargar = useCallback(() => { api.detalleVenta(ventaId).then(setD).catch((e) => setError(mensajeDeError(e))); }, [ventaId]);
  useEffect(cargar, [cargar]);
  useEffect(() => { if (!medioId && medios.length) setMedioId(medios[0].id); }, [medios, medioId]);

  if (!d) return <section className="panel">{error ? <p className="error">{error}</p> : <p className="vacio">Cargando…</p>}</section>;
  const c = d.cabecera;
  const anulada = c.estado === "ANULADA";
  const medio = medios.find((m) => m.id === medioId);
  const sinDevoluciones = d.lineas.every((l) => l.devuelta === 0);

  const pedidas = d.lineas
    .map((l) => ({ l, q: Number(cantidades[l.ventaDetalleId] || "0") }))
    .filter((x) => x.q > 0);
  const aDevolver = pedidas.reduce((a, { l, q }) => a + (q >= l.cantidad - l.devuelta ? l.netoCentavos - Math.floor((l.netoCentavos * l.devuelta) / l.cantidad) : Math.floor((l.netoCentavos * (l.devuelta + q)) / l.cantidad) - Math.floor((l.netoCentavos * l.devuelta) / l.cantidad)), 0);

  async function enviar(e: FormEvent, anular: boolean) {
    e.preventDefault();
    setError("");
    if (!motivo.trim()) return setError("Escriba el motivo");
    if (!anular) {
      for (const { l, q } of pedidas) {
        if (!Number.isInteger(q) || q > l.cantidad - l.devuelta) return setError(`${l.descripcion}: solo se puede devolver ${l.cantidad - l.devuelta}`);
      }
      if (pedidas.length === 0) return setError("Indique cuánto se devuelve de al menos una línea");
    } else if (!window.confirm(`¿Anular la venta N.º ${c.numero} completa? Se reembolsan ${bs(c.totalCentavos)} y el stock vuelve a Devoluciones.`)) {
      return;
    }
    setOcupado(true);
    try {
      const pedido = {
        claveOperacion: clave.current, ventaId, motivo: motivo.trim(), medioPagoId: medioId || undefined, referencia: referencia.trim() || undefined,
        lineas: anular ? [] : pedidas.map(({ l, q }) => ({ ventaDetalleId: l.ventaDetalleId, cantidad: q })),
      };
      const r = anular ? await api.anularVenta(pedido) : await api.registrarDevolucion(pedido);
      clave.current = crypto.randomUUID();
      setCantidades({}); setMotivo(""); setReferencia("");
      alTerminar(`${anular ? "Venta anulada" : "Devolución registrada"}: reembolse ${bs(r.reembolsoCentavos)} por ${medio?.nombre.toLowerCase() ?? "el medio elegido"}`);
      cargar();
    } catch (err) { setError(mensajeDeError(err)); } finally { setOcupado(false); }
  }

  return (
    <form className="panel" onSubmit={(e) => void enviar(e, false)}>
      <h2>Venta N.º {c.numero} · {bs(c.totalCentavos)}</h2>
      <p className="vacio">{c.usuario} · {hora(c.fechaHora)} {anulada && <span className="badge danger">Anulada</span>}</p>
      <table>
        <thead><tr><th>Producto</th><th className="num">Importe</th><th>Devolver</th></tr></thead>
        <tbody>
          {d.lineas.map((l) => {
            const quedan = l.cantidad - l.devuelta;
            return (
              <tr key={l.ventaDetalleId}>
                <td>{l.descripcion}<br /><small>{l.cantidad} × {bs(l.precioUnitarioCentavos)}{l.devuelta > 0 && ` · ya devuelto ${l.devuelta}`}</small></td>
                <td className="num">{bs(l.netoCentavos)}</td>
                <td>
                  {!anulada && quedan > 0 && (
                    <input className="cant" aria-label={`Cuántas devuelve de ${l.descripcion}`} value={cantidades[l.ventaDetalleId] ?? ""} inputMode="numeric" placeholder={`0 a ${quedan}`} title={`Cuántas devuelve (máximo ${quedan})`}
                      onChange={(e) => setCantidades({ ...cantidades, [l.ventaDetalleId]: e.target.value })} />
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {d.devoluciones.length > 0 && (
        <p className="vacio">
          {d.devoluciones.map((x, i) => <span key={i}>{x.tipo === "ANULACION" ? "Anulación" : "Devolución"} de {bs(x.reembolsoCentavos)} por {x.usuario}: {x.motivo}<br /></span>)}
        </p>
      )}
      {d.conPuntosODescuento && <p className="error">Esta venta usó puntos o descuento adicional; todavía no se puede devolver desde aquí.</p>}
      {!anulada && !d.conPuntosODescuento && d.lineas.some((l) => l.cantidad > l.devuelta) && (
        <>
          <label>Motivo<input value={motivo} onChange={(e) => setMotivo(e.target.value)} placeholder="Por qué se devuelve" /></label>
          <label>Reembolsar por
            <select value={medioId} onChange={(e) => setMedioId(Number(e.target.value))}>
              {medios.map((m) => <option key={m.id} value={m.id}>{m.nombre}</option>)}
            </select>
          </label>
          {medio && !medio.esEfectivo && <label>Referencia<input value={referencia} onChange={(e) => setReferencia(e.target.value)} /></label>}
          {aDevolver > 0 && <p className="total">Se reembolsan {bs(aDevolver)}</p>}
          {error && <p className="error">{error}</p>}
          <button className="btn-primary" disabled={ocupado || pedidas.length === 0}>Registrar devolución</button>
          {puedeAnular && sinDevoluciones && (
            <button type="button" className="btn-danger separado" disabled={ocupado} onClick={(e) => void enviar(e, true)}>Anular venta completa</button>
          )}
        </>
      )}
      {(anulada || d.conPuntosODescuento) && error && <p className="error">{error}</p>}
    </form>
  );
}

/** Lo devuelto que espera en la ubicación Devoluciones: se reingresa a una ubicación de venta o se da de baja. */
function PorRevisar({ filas, cargar }: { filas: PendienteRevision[]; cargar: () => void }) {
  const [ubicaciones, setUbicaciones] = useState<FilaUbicacion[]>([]);
  const [error, setError] = useState("");
  const [aviso, setAviso] = useState("");
  const [motivos, setMotivos] = useState<Record<string, string>>({});
  useEffect(() => { api.listarUbicaciones().then(setUbicaciones).catch(() => {}); }, []);
  const destino = ubicaciones.find((u) => u.permiteVenta);

  async function accion(f: PendienteRevision, que: "reingresar" | "baja") {
    setError(""); setAviso("");
    const clave = crypto.randomUUID();
    try {
      if (que === "reingresar") {
        if (!destino) return setError("No hay una ubicación de venta");
        await api.reingresarDevolucion(f.loteId, destino.id, f.cantidad, clave);
        setAviso(`${f.producto}: ${f.cantidad} vuelven a ${destino.nombre}`);
      } else {
        const motivo = (motivos[`${f.loteId}`] ?? "").trim();
        if (!motivo) return setError("Escriba el motivo de la baja");
        await api.ajustarStock({ loteId: f.loteId, ubicacionId: f.ubicacionId, tipo: "BAJA_DANO", cantidad: f.cantidad, motivo, claveOperacion: clave });
        setAviso(`${f.producto}: baja de ${f.cantidad} ${f.unidadBase}`);
      }
      cargar();
    } catch (e) { setError(mensajeDeError(e)); }
  }

  return (
    <>
      <h3>Por revisar (devuelto)</h3>
      {error && <p className="error">{error}</p>}
      {aviso && <p className="exito">{aviso}</p>}
      {filas.length === 0 ? <p className="vacio">Nada espera revisión.</p> : (
        <table>
          <thead><tr><th>Producto</th><th>Destino</th></tr></thead>
          <tbody>
            {filas.map((f) => (
              <tr key={`${f.loteId}`}>
                <td>
                  {f.producto}<br />
                  <small>Lote {f.lote}{f.vencimiento && ` · vence ${f.vencimiento}`} · {f.cantidad} {f.unidadBase}{f.impedimento && <><br />{f.impedimento}</>}</small>
                </td>
                <td>
                  <button disabled={!!f.impedimento || !destino} onClick={() => void accion(f, "reingresar")}>Reingresar{destino ? ` a ${destino.nombre}` : ""}</button>
                  <input aria-label={`Motivo de la baja: ${f.producto}`} value={motivos[`${f.loteId}`] ?? ""} placeholder="Motivo de la baja" onChange={(e) => setMotivos({ ...motivos, [`${f.loteId}`]: e.target.value })} />
                  <button className="btn-danger" onClick={() => void accion(f, "baja")}>Dar de baja</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </>
  );
}
