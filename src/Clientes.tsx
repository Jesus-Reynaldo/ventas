import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { Maestro } from "./ui";
import { api, mensajeDeError, type FilaCliente, type FilaMovimientoPuntos, type TipoDocumento, type UsuarioSesion } from "./api";

const TEXTO_MOVIMIENTO: Record<string, string> = {
  ACUMULACION: "Ganados en una compra", CANJE: "Canjeados", VENCIMIENTO: "Vencidos", AJUSTE: "Ajuste",
  REVERSO_ACUMULACION: "Revertidos por devolución", RESTITUCION_CANJE: "Devueltos por devolución",
};

export default function Clientes({ yo }: { yo: UsuarioSesion }) {
  const puedeAjustar = yo.permisos.includes("fidelidad.ajustar");
  const [texto, setTexto] = useState("");
  const [lista, setLista] = useState<FilaCliente[]>([]);
  const [elegidoId, setElegidoId] = useState<number | null>(null);
  const [nuevo, setNuevo] = useState(false);
  const [error, setError] = useState("");

  const cargar = useCallback(() => { api.buscarClientes(texto).then(setLista).catch((e) => setError(mensajeDeError(e))); }, [texto]);
  useEffect(() => { const t = setTimeout(cargar, 200); return () => clearTimeout(t); }, [cargar]);
  const elegido = lista.find((c) => c.clienteId === elegidoId) ?? null;

  return (
    <Maestro
      hayDetalle={nuevo || !!elegido}
      alVolver={() => { setNuevo(false); setElegidoId(null); }}
      lista={
        <section className="panel">
          <h2>Clientes</h2>
          <input value={texto} onChange={(e) => setTexto(e.target.value)} aria-label="Buscar cliente" placeholder="Nombre o número de documento" />
          <button className={!nuevo && !elegido ? "btn-primary" : ""} onClick={() => { setNuevo(true); setElegidoId(null); }}>Nuevo cliente</button>
          {error && <p className="error" role="alert">{error}</p>}
          {lista.length === 0 ? <p className="vacio">No hay clientes{texto.trim() ? " con ese nombre o documento" : ""}.</p> : (
            <ul className="resultados">
              {lista.map((c) => (
                <li key={c.clienteId}>
                  <button className={elegidoId === c.clienteId ? "activo" : ""} onClick={() => { setElegidoId(c.clienteId); setNuevo(false); }}>
                    <span>{c.nombre}</span>
                    <span className="monto">{c.puntosDisponibles !== null ? `${c.puntosDisponibles} pts` : ""}</span>
                    <small>{c.tipoDocumento} {c.numeroDocumento}{c.complemento && `-${c.complemento}`}{!c.aceptaPrograma && <span className="badge">sin programa</span>}</small>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      }
      detalle={
        nuevo ? <FormCliente inicial={null} alGuardar={(id) => { setNuevo(false); setElegidoId(id); cargar(); }} alCerrar={() => setNuevo(false)} />
          : elegido ? <Detalle key={elegido.clienteId} c={elegido} puedeAjustar={puedeAjustar} alCambiar={cargar} />
          : <section className="panel"><p className="vacio">Elija un cliente para ver sus datos y sus puntos.</p></section>
      }
    />
  );
}

function Detalle({ c, puedeAjustar, alCambiar }: { c: FilaCliente; puedeAjustar: boolean; alCambiar: () => void }) {
  const [movimientos, setMovimientos] = useState<FilaMovimientoPuntos[]>([]);
  const [puntos, setPuntos] = useState("");
  const [motivo, setMotivo] = useState("");
  const [msg, setMsg] = useState<{ tipo: "error" | "exito"; texto: string } | null>(null);
  const clave = useRef(crypto.randomUUID());

  const cargar = useCallback(() => { api.movimientosPuntos(c.clienteId).then(setMovimientos).catch(() => setMovimientos([])); }, [c.clienteId]);
  useEffect(cargar, [cargar]);

  const n = Number(puntos);
  async function ajustar(e: FormEvent) {
    e.preventDefault();
    if (!Number.isInteger(n) || n === 0 || !motivo.trim()) return;
    setMsg(null);
    try {
      await api.ajustarPuntos(c.clienteId, n, motivo.trim(), clave.current);
      clave.current = crypto.randomUUID();
      setPuntos(""); setMotivo(""); setMsg({ tipo: "exito", texto: "Puntos ajustados" });
      cargar(); alCambiar();
    } catch (err) { setMsg({ tipo: "error", texto: mensajeDeError(err) }); }
  }

  return (
    <>
      <FormCliente inicial={c} alGuardar={() => alCambiar()} />
      {c.aceptaPrograma && (
        <section className="panel">
          <h3>Puntos: {c.puntosDisponibles ?? 0} disponibles</h3>
          {c.puntosDisponibles !== null && c.puntosDisponibles < 0 && <p className="vacio">Debe puntos por una devolución: se descuentan de sus próximas compras.</p>}
          {movimientos.length === 0 ? <p className="vacio">Todavía no tiene movimientos.</p> : (
            <div className="tabla">
              <table>
                <thead><tr><th>Fecha</th><th>Movimiento</th><th className="num">Puntos</th></tr></thead>
                <tbody>
                  {movimientos.map((m, i) => (
                    <tr key={i}>
                      <td>{m.fechaHora}<br /><small>{m.usuario}</small></td>
                      <td>{TEXTO_MOVIMIENTO[m.tipo] ?? m.tipo}<br /><small>{[m.ventaNumero !== null && `venta N.º ${m.ventaNumero}`, m.venceEl && `vence ${m.venceEl}`, m.motivo].filter(Boolean).join(" · ")}</small></td>
                      <td className="num">{m.puntos > 0 ? `+${m.puntos}` : m.puntos}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {puedeAjustar && (
            <form className="fila fin" onSubmit={ajustar}>
              <label>Ajuste (negativo resta)<input className="cant" value={puntos} inputMode="numeric" onChange={(e) => setPuntos(e.target.value)} /></label>
              <label>Motivo<input value={motivo} onChange={(e) => setMotivo(e.target.value)} /></label>
              <button className="btn-secondary" disabled={!Number.isInteger(n) || n === 0 || !motivo.trim()}>Ajustar</button>
            </form>
          )}
          {msg && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
        </section>
      )}
    </>
  );
}

/** Alta o edición de un cliente. Al crear, `alGuardar` recibe su id y su número de documento. */
export function FormCliente({ inicial, documento = "", alGuardar, alCerrar }: {
  inicial: FilaCliente | null; documento?: string; alGuardar: (id: number, documento: string) => void; alCerrar?: () => void;
}) {
  const [tipo, setTipo] = useState<TipoDocumento>(inicial?.tipoDocumento ?? "CI");
  const [numero, setNumero] = useState(inicial?.numeroDocumento ?? documento);
  const [complemento, setComplemento] = useState(inicial?.complemento ?? "");
  const [nombre, setNombre] = useState(inicial?.nombre ?? "");
  const [telefono, setTelefono] = useState(inicial?.telefono ?? "");
  const [email, setEmail] = useState(inicial?.email ?? "");
  const [acepta, setAcepta] = useState(inicial?.aceptaPrograma ?? false);
  const [msg, setMsg] = useState<{ tipo: "error" | "exito"; texto: string } | null>(null);
  const [ocupado, setOcupado] = useState(false);

  async function enviar(e: FormEvent) {
    e.preventDefault();
    setOcupado(true); setMsg(null);
    const datos = { tipoDocumento: tipo, numeroDocumento: numero.trim(), complemento: complemento.trim(), nombre: nombre.trim(), telefono: telefono.trim() || undefined, email: email.trim() || undefined, aceptaPrograma: acepta };
    try {
      if (inicial) { await api.editarCliente(inicial.clienteId, datos); setMsg({ tipo: "exito", texto: "Cliente guardado" }); alGuardar(inicial.clienteId, datos.numeroDocumento); }
      else alGuardar(await api.crearCliente(datos), datos.numeroDocumento);
    } catch (err) { setMsg({ tipo: "error", texto: mensajeDeError(err) }); } finally { setOcupado(false); }
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h3>{inicial ? inicial.nombre : "Nuevo cliente"}</h3>
      <div className="dos-campos">
        <label>Documento
          <select value={tipo} disabled={!!inicial} onChange={(e) => setTipo(e.target.value as TipoDocumento)}>
            <option value="CI">CI</option><option value="NIT">NIT</option><option value="PASAPORTE">Pasaporte</option><option value="OTRO">Otro</option>
          </select>
        </label>
        <label>Número<input data-autofocus={!inicial || undefined} value={numero} disabled={!!inicial} onChange={(e) => setNumero(e.target.value)} /></label>
        <label>Complemento (opcional)<input value={complemento} disabled={!!inicial} onChange={(e) => setComplemento(e.target.value)} /></label>
        <label>Nombre<input value={nombre} onChange={(e) => setNombre(e.target.value)} /></label>
        <label>Teléfono (opcional)<input value={telefono} onChange={(e) => setTelefono(e.target.value)} /></label>
        <label>Correo (opcional)<input value={email} onChange={(e) => setEmail(e.target.value)} /></label>
      </div>
      <label className="casilla">
        <input type="checkbox" checked={acepta} onChange={(e) => setAcepta(e.target.checked)} /> Acepta participar en el programa de puntos (guarda sus compras para sumar puntos)
      </label>
      {msg && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
      <div className="fila">
        <button className="btn-primary" disabled={ocupado || !nombre.trim() || !numero.trim()}>{inicial ? "Guardar" : "Registrar"}</button>
        {alCerrar && <button type="button" onClick={alCerrar}>Cancelar</button>}
      </div>
    </form>
  );
}
