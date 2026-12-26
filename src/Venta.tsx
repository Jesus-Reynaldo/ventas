import { useCallback, useEffect, useRef, useState } from "react";
import { Dialogo } from "./ui";
import { api, aCentavos, bs, mensajeDeError, type Cotizacion, type DescuentoVenta, type FilaCliente, type ItemBusqueda, type MedioPago, type Turno, type VentaOk } from "./api";
import { FormCliente } from "./Clientes";

interface Linea {
  item: ItemBusqueda;
  cantidad: number;
}

/** Descuento manual que se está armando: al total o a una línea (índice del carrito). */
interface DescuentoForm {
  alcance: "total" | number;
  montoCentavos: number;
  motivo: string;
  autorizacion?: { login: string; clave: string };
}

function aPedido(d: DescuentoForm | null): DescuentoVenta | undefined {
  if (!d) return undefined;
  return {
    totalCentavos: d.alcance === "total" ? d.montoCentavos : 0,
    porLinea: d.alcance === "total" ? [] : [{ linea: d.alcance, montoCentavos: d.montoCentavos }],
    motivo: d.motivo,
    autorizacion: d.autorizacion,
  };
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
  // Texto a medio escribir en el campo de cantidad: no toca el carrito hasta que sea un número válido.
  const [editando, setEditando] = useState<{ id: number; texto: string } | null>(null);
  const [descuento, setDescuento] = useState<DescuentoForm | null>(null);
  const [verDescuento, setVerDescuento] = useState(false);
  const [cotizacion, setCotizacion] = useState<Cotizacion | null>(null);
  const [cliente, setCliente] = useState<FilaCliente | null>(null);
  const [canje, setCanje] = useState("");
  const [verCliente, setVerCliente] = useState(false);
  const [errorCotizacion, setErrorCotizacion] = useState("");
  // La clave identifica este intento de venta: si se reintenta, el backend no la duplica.
  const clave = useRef(crypto.randomUUID());
  const buscador = useRef<HTMLInputElement>(null);

  const bruto = carrito.reduce((s, l) => s + l.cantidad * (l.item.precioCentavos ?? 0), 0);
  // El total sale de la cotización (promociones y descuentos); mientras llega, el bruto.
  const total = cotizacion?.totalCentavos ?? bruto;
  const medio = medios.find((m) => m.id === medioId);
  const lineasPedido = carrito.map((l) => ({ presentacionId: l.item.presentacionId, cantidad: l.cantidad }));
  const canjePuntos = Number(canje) || 0;
  const claveCarrito = JSON.stringify([lineasPedido, descuento, cliente?.clienteId, canjePuntos]);

  // Cada cambio del carrito o del descuento vuelve a cotizar en el backend.
  useEffect(() => {
    setErrorCotizacion("");
    if (carrito.length === 0) { setCotizacion(null); return; }
    let vivo = true;
    const t = setTimeout(() => {
      api.cotizarVenta({ claveOperacion: clave.current, lineas: lineasPedido, descuento: aPedido(descuento), clienteId: cliente?.clienteId, canjePuntos })
        .then((c) => vivo && setCotizacion(c))
        .catch((e) => { if (vivo) { setCotizacion(null); setErrorCotizacion(mensajeDeError(e)); } });
    }, 150);
    return () => { vivo = false; clearTimeout(t); };
    // claveCarrito resume carrito y descuento.
  }, [claveCarrito]);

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
    buscador.current?.focus();
  }

  const fijarCantidad = (id: number, cantidad: number) =>
    setCarrito((c) => c.map((l) => (l.item.presentacionId === id ? { ...l, cantidad } : l)));
  const quitar = (id: number) => { setCarrito((c) => c.filter((l) => l.item.presentacionId !== id)); setDescuento(null); };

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
    if (cotizacion?.faltaAutorizacion) return setError("El descuento supera su tope: pida la autorización de un supervisor");
    setEnviando(true);
    try {
      const r = await api.confirmarVenta({
        claveOperacion: clave.current,
        lineas: lineasPedido,
        pagos: [{ medioPagoId: medioId, montoCentavos: total, entregadoCentavos: entregado, referencia: referencia || undefined }],
        descuento: aPedido(descuento),
        clienteId: cliente?.clienteId,
        canjePuntos,
      });
      setOk(r); setCarrito([]); setRecibido(""); setReferencia(""); setTexto(""); setDescuento(null); setCliente(null); setCanje("");
      clave.current = crypto.randomUUID();
      buscador.current?.focus();
    } catch (e) { setError(mensajeDeError(e)); }
    finally { setEnviando(false); }
  }

  const entregado = medio?.esEfectivo ? aCentavos(recibido || "") : null;
  const vuelto = entregado !== null ? entregado - total : 0;

  if (turno === undefined) return <p>Cargando…</p>;
  if (turno === null) {
    return (
      <section className="panel angosto">
        <h2>Abrir turno de caja</h2>
        <label>Efectivo inicial (Bs)
          <input value={apertura} onChange={(e) => setApertura(e.target.value)} inputMode="decimal" />
        </label>
        <button className="btn-primary" onClick={abrirTurno}>Abrir turno</button>
        {error && <p className="error" role="alert">{error}</p>}
      </section>
    );
  }

  return (
    <div className="venta">
      <section className="panel">
        <input ref={buscador} autoFocus aria-label="Buscar producto" placeholder="Buscar por nombre, código o escanear…" value={texto}
               onChange={(e) => setTexto(e.target.value)} onKeyDown={(e) => e.key === "Enter" && alEnter()} />
        <ul className="resultados">
          {resultados.map((r) => {
            const bloqueado = r.requiereReceta || !r.precioCentavos || r.disponible < 1;
            return (
              <li key={r.presentacionId}>
                <button disabled={bloqueado} onClick={() => agregar(r)}>
                  <span>{r.nombre} · {r.presentacion}</span>
                  <span className="monto">{r.precioCentavos ? bs(r.precioCentavos) : "sin precio"}</span>
                  <small>{r.requiereReceta ? "Requiere receta (aún no disponible)" : `Disponible: ${r.disponible}`}</small>
                </button>
              </li>
            );
          })}
          {resultados.length === 0 && (
            <li className="vacio">{texto.trim() ? `No encontramos «${texto.trim()}». Pruebe con el nombre o el código.` : "Todavía no hay productos para vender. Créelos en Productos."}</li>
          )}
        </ul>
      </section>

      <section className="panel">
        <h2>Venta</h2>
        <div className="lineas">
          {carrito.length === 0 ? <p className="vacio">Busque o escanee un producto para agregarlo.</p> : (
            <table>
              <thead><tr><th>Producto</th><th>Cantidad</th><th className="num">Importe</th><th /></tr></thead>
              <tbody>
                {carrito.map((l, i) => {
                  const id = l.item.presentacionId;
                  const nombre = `${l.item.nombre} · ${l.item.presentacion}`;
                  const cot = cotizacion?.lineas[i];
                  return (
                    <tr key={id}>
                      <td>
                        {nombre}
                        {cot && cot.descuentoCentavos > 0 && (
                          <><br /><small><span className="badge success">−{bs(cot.descuentoCentavos)}</span> {cot.manual ? "Descuento manual" : cot.promociones.join(", ")}</small></>
                        )}
                      </td>
                      <td>
                        <span className="cantidad">
                          <button aria-label={`Restar uno: ${nombre}`} disabled={l.cantidad <= 1} onClick={() => fijarCantidad(id, l.cantidad - 1)}>−</button>
                          <input inputMode="numeric" aria-label={`Cantidad: ${nombre}`} value={editando?.id === id ? editando.texto : l.cantidad}
                                 onChange={(e) => {
                                   const t = e.target.value.replace(/\D/g, "");
                                   setEditando({ id, texto: t });
                                   if (Number(t) > 0) fijarCantidad(id, Number(t));
                                 }}
                                 onBlur={() => setEditando(null)} />
                          <button aria-label={`Sumar uno: ${nombre}`} onClick={() => fijarCantidad(id, l.cantidad + 1)}>+</button>
                        </span>
                      </td>
                      <td className="num">{bs(cot ? cot.netoCentavos : l.cantidad * (l.item.precioCentavos ?? 0))}</td>
                      <td className="num"><button className="btn-secondary btn-sm" aria-label={`Quitar ${nombre}`} onClick={() => quitar(id)}>Quitar</button></td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </div>
        <div className="cobro">
          <div className="fila">
            {cliente ? (
              <>
                <span>Cliente: <b>{cliente.nombre}</b>{cotizacion?.puntosDisponibles != null && ` · ${cotizacion.puntosDisponibles} puntos`}</span>
                <button className="btn-secondary btn-sm" onClick={() => { setCliente(null); setCanje(""); }}>Quitar cliente</button>
              </>
            ) : <button className="btn-secondary btn-sm" onClick={() => setVerCliente(true)}>Cliente (opcional)</button>}
          </div>
          {cliente && cotizacion?.puntosDisponibles != null && cotizacion.maxCanjePuntos > 0 && (
            <label>Canjear puntos (hasta {cotizacion.maxCanjePuntos})
              <input value={canje} inputMode="numeric" placeholder="0" onChange={(e) => setCanje(e.target.value.replace(/\D/g, ""))} />
            </label>
          )}
          {cotizacion && (cotizacion.descuentoCentavos > 0 || cotizacion.canjeCentavos > 0) && (
            <p className="total">Subtotal {bs(cotizacion.brutoCentavos)}{cotizacion.descuentoCentavos > 0 && ` · Descuentos −${bs(cotizacion.descuentoCentavos)}`}{cotizacion.canjeCentavos > 0 && ` · Puntos −${bs(cotizacion.canjeCentavos)}`}</p>
          )}
          {cliente && cotizacion && cotizacion.puntosAGanar > 0 && <p className="vacio">Con esta compra gana {cotizacion.puntosAGanar} punto(s).</p>}
          <p className="total grande">Total: {bs(total)}</p>
          {carrito.length > 0 && (
            <div className="fila">
              <button className="btn-secondary btn-sm" onClick={() => setVerDescuento(true)}>{descuento ? "Cambiar descuento" : "Aplicar descuento"}</button>
              {descuento && <button className="btn-secondary btn-sm" onClick={() => setDescuento(null)}>Quitar descuento</button>}
            </div>
          )}
          {descuento && cotizacion && !cotizacion.lineas.some((l) => l.manual) && (
            <p className="vacio">El descuento manual no se aplicó: las promociones dan más. Con la autorización de un supervisor, el manual las reemplaza.</p>
          )}
          {cotizacion?.faltaAutorizacion && <p className="error">El descuento supera su tope: pida la autorización de un supervisor.</p>}
          {errorCotizacion && <p className="error" role="alert">{errorCotizacion}</p>}
          {medios.length <= 4 ? (
            <div className="segmentado" role="group" aria-label="Medio de pago">
              {medios.map((m) => <button key={m.id} aria-pressed={m.id === medioId} onClick={() => setMedioId(m.id)}>{m.nombre}</button>)}
            </div>
          ) : (
            <label>Medio de pago
              <select value={medioId} onChange={(e) => setMedioId(Number(e.target.value))}>
                {medios.map((m) => <option key={m.id} value={m.id}>{m.nombre}</option>)}
              </select>
            </label>
          )}
          {medio?.esEfectivo ? (
            <label>Recibido (Bs)
              <input value={recibido} placeholder={(total / 100).toFixed(2)} inputMode="decimal" onChange={(e) => setRecibido(e.target.value)} />
            </label>
          ) : (
            <label>Referencia
              <input value={referencia} onChange={(e) => setReferencia(e.target.value)} />
            </label>
          )}
          {carrito.length > 0 && vuelto > 0 && <p className="total">Vuelto: {bs(vuelto)}</p>}
          <button className="btn-primary" disabled={carrito.length === 0 || enviando || !cotizacion || cotizacion.faltaAutorizacion} onClick={cobrar}>{total > 0 ? `Cobrar ${bs(total)}` : "Cobrar"}</button>
          {error && <p className="error" role="alert">{error}</p>}
          {ok && (
            <p className="exito" role="status">
              Venta N.º {ok.numero} por {bs(ok.totalCentavos)}{ok.vueltoCentavos > 0 && ` · Vuelto ${bs(ok.vueltoCentavos)}`}
              {ok.repetida && " (ya estaba registrada)"}
            </p>
          )}
          {ok && <button onClick={() => api.ticketVenta(ok.ventaId).then(setTicket).catch((e) => setError(mensajeDeError(e)))}>Ver ticket</button>}
        </div>
        {verCliente && (
          <Dialogo titulo="Cliente" alCerrar={() => setVerCliente(false)}>
            <ElegirCliente alElegir={(c) => { setCliente(c); setCanje(""); setVerCliente(false); }} alCerrar={() => setVerCliente(false)} />
          </Dialogo>
        )}
        {verDescuento && (
          <Dialogo titulo="Descuento" alCerrar={() => setVerDescuento(false)}>
            <FormDescuento carrito={carrito} bruto={bruto} actual={descuento} pideAutorizacion={!!cotizacion?.faltaAutorizacion}
              alAplicar={(d) => { setDescuento(d); setVerDescuento(false); }} alCerrar={() => setVerDescuento(false)} />
          </Dialogo>
        )}
        {ticket && (
          <Dialogo titulo="Ticket" clase="ticket" alCerrar={() => { setTicket(null); buscador.current?.focus(); }}>
            <pre id="ticket">{ticket}</pre>
            <div className="fila">
              <button className="btn-primary" data-autofocus onClick={() => window.print()}>Imprimir (80 mm)</button>
              <button onClick={() => setTicket(null)}>Cerrar</button>
            </div>
          </Dialogo>
        )}
      </section>
    </div>
  );
}

/** Busca un cliente por nombre o documento, o lo registra en el momento. */
function ElegirCliente({ alElegir, alCerrar }: { alElegir: (c: FilaCliente) => void; alCerrar: () => void }) {
  const [texto, setTexto] = useState("");
  const [lista, setLista] = useState<FilaCliente[]>([]);
  const [nuevo, setNuevo] = useState(false);
  useEffect(() => {
    if (texto.trim().length < 2) { setLista([]); return; }
    const t = setTimeout(() => { api.buscarClientes(texto).then((l) => setLista(l.filter((c) => c.activo))).catch(() => {}); }, 200);
    return () => clearTimeout(t);
  }, [texto]);

  if (nuevo) {
    // Recién creado: se busca por su documento para tenerlo con sus puntos.
    return <FormCliente inicial={null} documento={/^\d+$/.test(texto.trim()) ? texto.trim() : ""} alGuardar={async (id, documento) => {
      const c = (await api.buscarClientes(documento)).find((x) => x.clienteId === id);
      if (c) alElegir(c);
    }} alCerrar={() => setNuevo(false)} />;
  }
  return (
    <div className="panel">
      <h3>Cliente</h3>
      <input data-autofocus value={texto} placeholder="Nombre o número de documento" onChange={(e) => setTexto(e.target.value)} aria-label="Buscar cliente" />
      {lista.length > 0 && (
        <ul className="resultados">
          {lista.map((c) => (
            <li key={c.clienteId}>
              <button onClick={() => alElegir(c)}>
                <span>{c.nombre}</span>
                <span>{c.puntosDisponibles !== null ? `${c.puntosDisponibles} pts` : ""}</span>
                <small>{c.tipoDocumento} {c.numeroDocumento}{c.complemento && `-${c.complemento}`}</small>
              </button>
            </li>
          ))}
        </ul>
      )}
      {texto.trim().length >= 2 && lista.length === 0 && <p className="vacio">No encontramos a «{texto.trim()}».</p>}
      <div className="fila">
        <button className="btn-primary" onClick={() => setNuevo(true)}>Registrar cliente nuevo</button>
        <button onClick={alCerrar}>Cancelar</button>
      </div>
    </div>
  );
}

function FormDescuento({ carrito, bruto, actual, pideAutorizacion, alAplicar, alCerrar }: {
  carrito: Linea[]; bruto: number; actual: DescuentoForm | null; pideAutorizacion: boolean; alAplicar: (d: DescuentoForm) => void; alCerrar: () => void;
}) {
  const [alcance, setAlcance] = useState<"total" | number>(actual?.alcance ?? "total");
  const [modo, setModo] = useState<"bs" | "porcentaje">("bs");
  const [valor, setValor] = useState(actual ? (actual.montoCentavos / 100).toFixed(2) : "");
  const [motivo, setMotivo] = useState(actual?.motivo ?? "");
  const [conAutorizacion, setConAutorizacion] = useState(pideAutorizacion || !!actual?.autorizacion);
  const [login, setLogin] = useState(actual?.autorizacion?.login ?? "");
  const [clave, setClave] = useState(actual?.autorizacion?.clave ?? "");

  const base = alcance === "total" ? bruto : carrito[alcance].cantidad * (carrito[alcance].item.precioCentavos ?? 0);
  const n = aCentavos(valor);
  // En porcentaje, "12,5" se lee como 1250 centavos = 12,50 %.
  const monto = n === null ? null : modo === "bs" ? n : Math.round((base * n) / 10000);
  const valido = monto !== null && monto > 0 && monto <= base && motivo.trim() !== "" && (!conAutorizacion || (login.trim() !== "" && clave !== ""));

  return (
    <form className="panel" onSubmit={(e) => {
      e.preventDefault();
      if (!valido || monto === null) return;
      alAplicar({ alcance, montoCentavos: monto, motivo: motivo.trim(), autorizacion: conAutorizacion ? { login: login.trim(), clave } : undefined });
    }}>
      <h3>Descuento manual</h3>
      <label>Sobre
        <select value={String(alcance)} onChange={(e) => setAlcance(e.target.value === "total" ? "total" : Number(e.target.value))}>
          <option value="total">Toda la venta ({bs(bruto)})</option>
          {carrito.map((l, i) => <option key={l.item.presentacionId} value={i}>{l.item.nombre} · {l.item.presentacion}</option>)}
        </select>
      </label>
      <div className="segmentado" role="group" aria-label="Tipo de descuento">
        <button type="button" aria-pressed={modo === "bs"} onClick={() => setModo("bs")}>Bs</button>
        <button type="button" aria-pressed={modo === "porcentaje"} onClick={() => setModo("porcentaje")}>%</button>
      </div>
      <label>{modo === "bs" ? "Monto (Bs)" : "Porcentaje"}<input data-autofocus value={valor} inputMode="decimal" onChange={(e) => setValor(e.target.value)} /></label>
      {modo === "porcentaje" && monto !== null && <p className="vacio">Equivale a {bs(monto)}.</p>}
      {monto !== null && monto > base && <p className="error">El descuento supera el importe.</p>}
      <label>Motivo<input value={motivo} onChange={(e) => setMotivo(e.target.value)} /></label>
      <label className="casilla">
        <input type="checkbox" checked={conAutorizacion} onChange={(e) => setConAutorizacion(e.target.checked)} /> Autoriza un supervisor
      </label>
      {conAutorizacion && (
        <div className="dos-campos">
          <label>Usuario del supervisor<input value={login} autoComplete="off" onChange={(e) => setLogin(e.target.value)} /></label>
          <label>Contraseña<input type="password" value={clave} autoComplete="off" onChange={(e) => setClave(e.target.value)} /></label>
        </div>
      )}
      <p className="vacio">Un descuento manual no se suma a una promoción: sin autorización se queda el mayor; con autorización, el manual la reemplaza.</p>
      <div className="fila">
        <button className="btn-primary" disabled={!valido}>Aplicar</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}
