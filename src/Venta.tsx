import { useCallback, useEffect, useRef, useState } from "react";
import { api, aCentavos, bs, mensajeDeError, type ItemBusqueda, type MedioPago, type Turno, type VentaOk } from "./api";

interface Linea {
  item: ItemBusqueda;
  cantidad: number;
}

export default function Venta() {
  const [turno, setTurno] = useState<Turno | null | undefined>(undefined);
  const [apertura, setApertura] = useState("0");
  const [texto, setTexto] = useState("");
  const [resultados, setResultados] = useState<ItemBusqueda[]>([]);
  const [carrito, setCarrito] = useState<Linea[]>([]);
  const [medios, setMedios] = useState<MedioPago[]>([]);
  const [medioId, setMedioId] = useState<number>(1);
  const [recibido, setRecibido] = useState("");
  const [referencia, setReferencia] = useState("");
  const [error, setError] = useState("");
  const [ok, setOk] = useState<VentaOk | null>(null);
  const [enviando, setEnviando] = useState(false);
  const [ticket, setTicket] = useState<string | null>(null);
  // La clave identifica este intento de venta: si se reintenta, el backend no la duplica.
  const clave = useRef(crypto.randomUUID());
  const buscador = useRef<HTMLInputElement>(null);

  const total = carrito.reduce((s, l) => s + l.cantidad * (l.item.precioCentavos ?? 0), 0);
  const medio = medios.find((m) => m.id === medioId);

  useEffect(() => {
    api.turnoActual().then(setTurno).catch((e) => setError(mensajeDeError(e)));
    api.mediosDePago().then((m) => { setMedios(m); if (m[0]) setMedioId(m[0].id); }).catch(() => {});
  }, []);

  const buscar = useCallback(async (t: string) => {
    try { setResultados(await api.buscarProductos(t)); } catch (e) { setError(mensajeDeError(e)); }
  }, []);
  useEffect(() => { if (turno) buscar(texto); }, [texto, turno, buscar]);

  function agregar(item: ItemBusqueda) {
    setError(""); setOk(null);
    setCarrito((c) => {
      const i = c.findIndex((l) => l.item.presentacionId === item.presentacionId);
      if (i >= 0) return c.map((l, j) => (j === i ? { ...l, cantidad: l.cantidad + 1 } : l));
      return [...c, { item, cantidad: 1 }];
    });
  }

  // Un lector de códigos de barras escribe el código y envía Enter: si hay una sola coincidencia, se agrega.
  function alEnter() {
    const vendibles = resultados.filter((r) => !r.requiereReceta && r.precioCentavos);
    if (vendibles.length === 1) { agregar(vendibles[0]); setTexto(""); }
  }

  async function abrirTurno() {
    const c = aCentavos(apertura);
    if (c === null) return setError("Efectivo de apertura no válido");
    try { await api.abrirTurno(c); setTurno(await api.turnoActual()); setError(""); }
    catch (e) { setError(mensajeDeError(e)); }
  }

  async function cobrar() {
    setError("");
    const entregado = medio?.esEfectivo ? aCentavos(recibido || "") ?? total : total;
    if (entregado < total) return setError("El monto recibido es menor que el total");
    setEnviando(true);
    try {
      const r = await api.confirmarVenta({
        claveOperacion: clave.current,
        lineas: carrito.map((l) => ({ presentacionId: l.item.presentacionId, cantidad: l.cantidad })),
        pagos: [{ medioPagoId: medioId, montoCentavos: total, entregadoCentavos: entregado, referencia: referencia || undefined }],
      });
      setOk(r); setCarrito([]); setRecibido(""); setReferencia(""); setTexto("");
      clave.current = crypto.randomUUID();
      buscador.current?.focus();
    } catch (e) { setError(mensajeDeError(e)); }
    finally { setEnviando(false); }
  }

  if (turno === undefined) return <p>Cargando…</p>;
  if (turno === null) {
    return (
      <section className="panel">
        <h2>Abrir turno de caja</h2>
        <label>Efectivo inicial (Bs)
          <input value={apertura} onChange={(e) => setApertura(e.target.value)} inputMode="decimal" />
        </label>
        <button onClick={abrirTurno}>Abrir turno</button>
        {error && <p className="error">{error}</p>}
      </section>
    );
  }

  return (
    <div className="venta">
      <section className="panel">
        <input ref={buscador} autoFocus placeholder="Buscar por nombre, código o escanear…" value={texto}
               onChange={(e) => setTexto(e.target.value)} onKeyDown={(e) => e.key === "Enter" && alEnter()} />
        <ul className="resultados">
          {resultados.map((r) => {
            const bloqueado = r.requiereReceta || !r.precioCentavos || r.disponible < 1;
            return (
              <li key={r.presentacionId}>
                <button disabled={bloqueado} onClick={() => agregar(r)}>
                  <span>{r.nombre} · {r.presentacion}</span>
                  <span>{r.precioCentavos ? bs(r.precioCentavos) : "sin precio"}</span>
                  <small>{r.requiereReceta ? "Requiere receta (aún no disponible)" : `Disponible: ${r.disponible}`}</small>
                </button>
              </li>
            );
          })}
          {resultados.length === 0 && <li className="vacio">Sin resultados</li>}
        </ul>
      </section>

      <section className="panel">
        <h2>Venta</h2>
        {carrito.length === 0 && <p className="vacio">Agregue productos</p>}
        <table>
          <tbody>
            {carrito.map((l) => (
              <tr key={l.item.presentacionId}>
                <td>{l.item.nombre} · {l.item.presentacion}</td>
                <td>
                  <input className="cant" type="number" min={0} value={l.cantidad}
                         onChange={(e) => {
                           const n = Math.max(0, Math.floor(Number(e.target.value) || 0));
                           setCarrito((c) => c.map((x) => (x === l ? { ...x, cantidad: n } : x)).filter((x) => x.cantidad > 0));
                         }} />
                </td>
                <td className="num">{bs(l.cantidad * (l.item.precioCentavos ?? 0))}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <p className="total">Total: {bs(total)}</p>
        <label>Medio de pago
          <select value={medioId} onChange={(e) => setMedioId(Number(e.target.value))}>
            {medios.map((m) => <option key={m.id} value={m.id}>{m.nombre}</option>)}
          </select>
        </label>
        {medio?.esEfectivo ? (
          <label>Recibido (Bs)
            <input value={recibido} placeholder={(total / 100).toFixed(2)} inputMode="decimal" onChange={(e) => setRecibido(e.target.value)} />
          </label>
        ) : (
          <label>Referencia
            <input value={referencia} onChange={(e) => setReferencia(e.target.value)} />
          </label>
        )}
        <button className="cobrar" disabled={carrito.length === 0 || enviando} onClick={cobrar}>Cobrar</button>
        {error && <p className="error">{error}</p>}
        {ok && (
          <p className="exito">
            Venta N.º {ok.numero} por {bs(ok.totalCentavos)}{ok.vueltoCentavos > 0 && ` · Vuelto ${bs(ok.vueltoCentavos)}`}
            {ok.repetida && " (ya estaba registrada)"}
          </p>
        )}
        {ok && <button onClick={() => api.ticketVenta(ok.ventaId).then(setTicket).catch((e) => setError(mensajeDeError(e)))}>Ver ticket</button>}
        {ticket && (
          <div className="ticket-modal">
            <pre id="ticket">{ticket}</pre>
            <button onClick={() => window.print()}>Imprimir (80 mm)</button>
            <button onClick={() => setTicket(null)}>Cerrar</button>
          </div>
        )}
      </section>
    </div>
  );
}
