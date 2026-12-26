import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { Maestro } from "./ui";
import {
  api, aCentavos, bs, mensajeDeError,
  type FilaCompra, type FilaDevolucionProveedor, type FilaPago, type FilaPorPagar, type FilaProveedor, type LoteDevolvible, type MedioPago, type MotivoDevolucionProveedor,
} from "./api";

const TEXTO_SITUACION: Record<FilaPorPagar["situacion"], { texto: string; badge: string }> = {
  PAGADA: { texto: "Pagada", badge: "success" },
  POR_PAGAR: { texto: "Por pagar", badge: "info" },
  VENCIDA: { texto: "Vencida", badge: "danger" },
  CONTADO_SIN_PAGAR: { texto: "Contado sin pagar", badge: "warning" },
};

const TEXTO_MOTIVO: Record<MotivoDevolucionProveedor, string> = {
  VENCIDO: "Vencido", DANADO: "Dañado", ERROR_ENTREGA: "Error en la entrega", RETIRO_SANITARIO: "Retiro sanitario", OTRO: "Otro",
};

// ---------------------------------------------------------------- Por pagar

export function PorPagar() {
  const [verPagadas, setVerPagadas] = useState(false);
  const [filas, setFilas] = useState<FilaPorPagar[]>([]);
  const [elegidaId, setElegidaId] = useState<number | null>(null);
  const [error, setError] = useState("");

  const cargar = useCallback(() => {
    api.listarPorPagar(!verPagadas).then(setFilas).catch((e) => setError(mensajeDeError(e)));
  }, [verPagadas]);
  useEffect(cargar, [cargar]);

  const elegida = filas.find((f) => f.compraId === elegidaId) ?? null;
  const pendiente = filas.filter((f) => f.saldoCentavos > 0).reduce((a, f) => a + f.saldoCentavos, 0);

  return (
    <Maestro
      hayDetalle={!!elegida}
      alVolver={() => setElegidaId(null)}
      lista={
        <section className="panel">
          <h2>Por pagar</h2>
          <p>Saldo pendiente con proveedores: <b>{bs(pendiente)}</b></p>
          <label className="casilla">
            <input type="checkbox" checked={verPagadas} onChange={(e) => setVerPagadas(e.target.checked)} /> Ver también las pagadas
          </label>
          {error && <p className="error" role="alert">{error}</p>}
          {filas.length === 0 ? <p className="vacio">No hay compras con saldo pendiente.</p> : (
            <ul className="resultados">
              {filas.map((f) => (
                <li key={f.compraId}>
                  <button className={elegidaId === f.compraId ? "activo" : ""} onClick={() => setElegidaId(f.compraId)}>
                    <span>{f.proveedor} · {f.documento}</span>
                    <span className="monto">{bs(f.saldoCentavos)}</span>
                    <small>
                      {f.condicion === "CREDITO" ? `Pagar hasta ${f.pagarHasta}` : `Contado, ${f.docFecha}`}
                      <span className={`badge ${TEXTO_SITUACION[f.situacion].badge}`}>{TEXTO_SITUACION[f.situacion].texto}</span>
                    </small>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      }
      detalle={!elegida ? <section className="panel"><p className="vacio">Elija una compra para ver sus pagos o registrar uno.</p></section> : <DetallePago key={elegida.compraId} f={elegida} alPagar={cargar} />}
    />
  );
}

function DetallePago({ f, alPagar }: { f: FilaPorPagar; alPagar: () => void }) {
  const [pagos, setPagos] = useState<FilaPago[]>([]);
  const [medios, setMedios] = useState<MedioPago[]>([]);
  const [medioId, setMedioId] = useState<number | "">("");
  const [monto, setMonto] = useState((f.saldoCentavos / 100).toFixed(2));
  const [referencia, setReferencia] = useState("");
  const [observacion, setObservacion] = useState("");
  const [msg, setMsg] = useState<{ tipo: "error" | "exito"; texto: string } | null>(null);
  const [ocupado, setOcupado] = useState(false);

  const cargarPagos = useCallback(() => { api.pagosCompra(f.compraId).then(setPagos).catch(() => setPagos([])); }, [f.compraId]);
  useEffect(cargarPagos, [cargarPagos]);
  useEffect(() => {
    api.mediosDePago().then((m) => { setMedios(m); setMedioId(m.find((x) => !x.esEfectivo)?.id ?? m[0]?.id ?? ""); }).catch(() => {});
  }, []);

  const medio = medios.find((m) => m.id === medioId);
  const centavos = aCentavos(monto);
  const valido = !!centavos && centavos <= f.saldoCentavos && medioId !== "" && (medio?.esEfectivo || referencia.trim() !== "");

  async function pagar(e: FormEvent) {
    e.preventDefault();
    if (!valido || !centavos) return;
    setOcupado(true); setMsg(null);
    try {
      await api.registrarPagoProveedor({ compraId: f.compraId, montoCentavos: centavos, medioPagoId: Number(medioId), referencia: referencia.trim() || undefined, observacion: observacion.trim() || undefined });
      setMsg({ tipo: "exito", texto: medio?.esEfectivo ? "Pago registrado: quedó como gasto en su turno de caja" : "Pago registrado" });
      setReferencia(""); setObservacion("");
      cargarPagos(); alPagar();
    } catch (err) { setMsg({ tipo: "error", texto: mensajeDeError(err) }); } finally { setOcupado(false); }
  }

  return (
    <>
      <section className="panel">
        <h2>{f.proveedor}</h2>
        <p className="vacio">{f.documento} · {f.docFecha} · {f.condicion === "CREDITO" ? `crédito hasta ${f.pagarHasta}` : "contado"}</p>
        <div className="tabla">
          <table>
            <tbody>
              <tr><td>Total del documento</td><td className="num">{bs(f.totalCentavos)}</td></tr>
              <tr><td>Pagado</td><td className="num">{bs(f.pagadoCentavos)}</td></tr>
              {f.creditoCentavos > 0 && <tr><td>Créditos por devoluciones</td><td className="num">{bs(f.creditoCentavos)}</td></tr>}
              <tr><td><b>Saldo</b></td><td className="num"><b>{bs(f.saldoCentavos)}</b></td></tr>
            </tbody>
          </table>
        </div>
        <h3>Pagos</h3>
        {pagos.length === 0 ? <p className="vacio">Sin pagos todavía.</p> : (
          <div className="tabla">
            <table>
              <thead><tr><th>Fecha</th><th>Medio</th><th className="num">Monto</th></tr></thead>
              <tbody>
                {pagos.map((p) => (
                  <tr key={p.pagoId}>
                    <td>{p.fechaHora}<br /><small>{p.usuario}{p.observacion && ` · ${p.observacion}`}</small></td>
                    <td>{p.medio}{p.referencia && <><br /><small>{p.referencia}</small></>}</td>
                    <td className="num">{bs(p.montoCentavos)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
      {f.saldoCentavos > 0 && (
        <form className="panel" onSubmit={pagar}>
          <h3>Registrar pago</h3>
          <div className="dos-campos">
            <label>Monto (Bs)<input value={monto} inputMode="decimal" onChange={(e) => setMonto(e.target.value)} /></label>
            <label>Medio
              <select value={medioId} onChange={(e) => setMedioId(Number(e.target.value))}>
                {medios.map((m) => <option key={m.id} value={m.id}>{m.nombre}</option>)}
              </select>
            </label>
            {!medio?.esEfectivo && <label>Referencia (número de transferencia, voucher…)<input value={referencia} onChange={(e) => setReferencia(e.target.value)} /></label>}
            <label>Observación (opcional)<input value={observacion} onChange={(e) => setObservacion(e.target.value)} /></label>
          </div>
          {medio?.esEfectivo && <p className="vacio">El efectivo sale de la caja: se anota como gasto en su turno abierto.</p>}
          {centavos !== null && centavos > f.saldoCentavos && <p className="error">El monto supera el saldo.</p>}
          {msg && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
          <div className="acciones"><button className="btn-primary" disabled={!valido || ocupado}>Registrar pago</button></div>
        </form>
      )}
    </>
  );
}

// ---------------------------------------------------------------- Devoluciones al proveedor

export function DevolucionesProveedor() {
  const [lista, setLista] = useState<FilaDevolucionProveedor[]>([]);
  const [nueva, setNueva] = useState(false);
  const [aviso, setAviso] = useState("");
  const [error, setError] = useState("");

  const cargar = useCallback(() => { api.listarDevolucionesProveedor(null).then(setLista).catch((e) => setError(mensajeDeError(e))); }, []);
  useEffect(cargar, [cargar]);

  if (nueva) return <FormDevolucion alTerminar={() => { setNueva(false); setAviso("Devolución registrada: el stock ya salió"); cargar(); }} alCerrar={() => setNueva(false)} />;

  return (
    <section className="panel">
      <h2>Devoluciones al proveedor</h2>
      <div className="acciones"><button className="btn-primary" onClick={() => { setAviso(""); setNueva(true); }}>Nueva devolución</button></div>
      {aviso && <p className="exito" role="status">{aviso}</p>}
      {error && <p className="error" role="alert">{error}</p>}
      {lista.length === 0 ? <p className="vacio">Todavía no se devolvió nada a un proveedor.</p> : (
        <div className="tabla">
          <table>
            <thead><tr><th>Fecha y proveedor</th><th>Motivo</th><th className="num">Unidades</th><th className="num">Crédito</th></tr></thead>
            <tbody>
              {lista.map((d) => (
                <tr key={d.devolucionId}>
                  <td>{d.proveedor}<br /><small>{d.fechaHora} · {d.documento}{d.compra && ` · compra ${d.compra}`} · {d.usuario}</small></td>
                  <td>{TEXTO_MOTIVO[d.motivo]}</td>
                  <td className="num">{d.unidades}</td>
                  <td className="num">{d.creditoCentavos > 0 ? bs(d.creditoCentavos) : "—"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function FormDevolucion({ alTerminar, alCerrar }: { alTerminar: () => void; alCerrar: () => void }) {
  const [proveedores, setProveedores] = useState<FilaProveedor[]>([]);
  const [compras, setCompras] = useState<FilaCompra[]>([]);
  const [proveedorId, setProveedorId] = useState<number | "">("");
  const [compraId, setCompraId] = useState<number | "">("");
  const [motivo, setMotivo] = useState<MotivoDevolucionProveedor>("VENCIDO");
  const [documento, setDocumento] = useState("");
  const [credito, setCredito] = useState("");
  const [observacion, setObservacion] = useState("");
  const [lotes, setLotes] = useState<LoteDevolvible[]>([]);
  const [cantidades, setCantidades] = useState<Record<string, string>>({});
  const [error, setError] = useState("");
  const [ocupado, setOcupado] = useState(false);
  // Una clave por intento: un doble clic no saca el stock dos veces.
  const clave = useRef(crypto.randomUUID());

  useEffect(() => {
    api.listarProveedores(true).then(setProveedores).catch(() => {});
    api.listarCompras("CONFIRMADA").then(setCompras).catch(() => {});
  }, []);
  useEffect(() => {
    setLotes([]); setCantidades({});
    if (proveedorId === "") return;
    api.lotesDevolviblesProveedor(proveedorId, compraId === "" ? null : compraId).then(setLotes).catch((e) => setError(mensajeDeError(e)));
  }, [proveedorId, compraId]);

  const clv = (l: LoteDevolvible) => `${l.loteId}-${l.ubicacionId}`;
  const elegidos = lotes.map((l) => ({ l, n: Number(cantidades[clv(l)] || 0) })).filter((x) => x.n !== 0);
  const cantidadesValidas = elegidos.every((x) => Number.isInteger(x.n) && x.n > 0 && x.n <= x.l.maximo);
  const creditoCentavos = credito.trim() === "" ? 0 : aCentavos(credito);
  const valido = proveedorId !== "" && documento.trim() !== "" && elegidos.length > 0 && cantidadesValidas && creditoCentavos !== null && (creditoCentavos === 0 || compraId !== "");
  const comprasDelProveedor = compras.filter((c) => c.proveedorId === proveedorId);

  async function enviar(e: FormEvent) {
    e.preventDefault();
    if (!valido) return;
    setOcupado(true); setError("");
    try {
      await api.registrarDevolucionProveedor({
        proveedorId, compraId: compraId === "" ? null : compraId, motivo, documento: documento.trim(), creditoCentavos: creditoCentavos ?? 0,
        observacion: observacion.trim() || undefined, lotes: elegidos.map((x) => ({ loteId: x.l.loteId, ubicacionId: x.l.ubicacionId, cantidad: x.n })), claveOperacion: clave.current,
      });
      alTerminar();
    } catch (err) { setError(mensajeDeError(err)); clave.current = crypto.randomUUID(); } finally { setOcupado(false); }
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h2>Nueva devolución al proveedor</h2>
      <div className="dos-campos">
        <label>Proveedor
          <select value={proveedorId} onChange={(e) => { setProveedorId(e.target.value ? Number(e.target.value) : ""); setCompraId(""); }}>
            <option value="">Elija un proveedor</option>
            {proveedores.map((p) => <option key={p.proveedorId} value={p.proveedorId}>{p.nombre}</option>)}
          </select>
        </label>
        <label>Compra (opcional; necesaria para un crédito)
          <select value={compraId} disabled={proveedorId === ""} onChange={(e) => setCompraId(e.target.value ? Number(e.target.value) : "")}>
            <option value="">Cualquier compra de este proveedor</option>
            {comprasDelProveedor.map((c) => <option key={c.compraId} value={c.compraId}>{c.docNumero} · {c.docFecha} · {bs(c.totalCentavos)}</option>)}
          </select>
        </label>
        <label>Motivo
          <select value={motivo} onChange={(e) => setMotivo(e.target.value as MotivoDevolucionProveedor)}>
            {(Object.keys(TEXTO_MOTIVO) as MotivoDevolucionProveedor[]).map((m) => <option key={m} value={m}>{TEXTO_MOTIVO[m]}</option>)}
          </select>
        </label>
        <label>Documento (nota de crédito, acta o guía)<input value={documento} onChange={(e) => setDocumento(e.target.value)} /></label>
        <label>Crédito que reconoce el proveedor (Bs; opcional)<input value={credito} inputMode="decimal" disabled={compraId === ""} onChange={(e) => setCredito(e.target.value)} placeholder="0,00" /></label>
        <label>Observación (opcional)<input value={observacion} onChange={(e) => setObservacion(e.target.value)} /></label>
      </div>
      {compraId === "" && <p className="vacio">El crédito baja el saldo de una compra: elija la compra para registrarlo.</p>}

      <h3>Qué se devuelve</h3>
      {proveedorId === "" ? <p className="vacio">Elija el proveedor para ver los lotes que se le compraron.</p>
        : lotes.length === 0 ? <p className="vacio">No hay lotes con saldo recibidos de este proveedor{compraId !== "" ? " en esa compra" : ""}.</p> : (
          <div className="tabla">
            <table>
              <thead><tr><th>Producto y lote</th><th>Ubicación</th><th className="num">Puede devolver</th><th>Cantidad</th></tr></thead>
              <tbody>
                {lotes.map((l) => (
                  <tr key={clv(l)}>
                    <td>{l.producto}<br /><small>Lote {l.numero}{l.vencimiento && ` · vence ${l.vencimiento}`}{l.estado !== "DISPONIBLE" && ` · ${l.estado.toLowerCase()}`}</small></td>
                    <td>{l.ubicacion}</td>
                    <td className="num">{l.maximo} {l.unidadBase}</td>
                    <td><input className="cant" value={cantidades[clv(l)] ?? ""} inputMode="numeric" placeholder="0" aria-label={`Cantidad a devolver: ${l.producto}, lote ${l.numero}`}
                      onChange={(e) => setCantidades({ ...cantidades, [clv(l)]: e.target.value })} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      {!cantidadesValidas && <p className="error">Revise las cantidades: cada una debe estar entre 1 y lo que se puede devolver.</p>}
      {error && <p className="error" role="alert">{error}</p>}
      <div className="fila">
        <button className="btn-primary" disabled={!valido || ocupado}>Registrar devolución</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}
