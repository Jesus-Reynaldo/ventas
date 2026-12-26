import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Dialogo } from "./ui";
import { api, mensajeDeError, type FilaUbicacionAdmin, type TipoUbicacion, type UsuarioSesion } from "./api";

type Mensaje = { tipo: "error" | "exito"; texto: string } | null;

const TEXTO_TIPO: Record<TipoUbicacion, string> = { GENERAL: "General", CUARENTENA: "Cuarentena", DESTRUCCION: "Para destrucción" };

export default function Ubicaciones({ yo }: { yo: UsuarioSesion }) {
  const puedeEditar = yo.permisos.includes("stock.ajustar");
  const [filas, setFilas] = useState<FilaUbicacionAdmin[]>([]);
  // `null`: diálogo cerrado; `"nueva"`: crear; una fila: editarla.
  const [edicion, setEdicion] = useState<FilaUbicacionAdmin | "nueva" | null>(null);
  const [msg, setMsg] = useState<Mensaje>(null);

  const cargar = useCallback(() => {
    api.listarUbicacionesAdmin().then(setFilas).catch((e) => setMsg({ tipo: "error", texto: mensajeDeError(e) }));
  }, []);
  useEffect(cargar, [cargar]);

  async function hacer(op: () => Promise<unknown>, exito: string): Promise<boolean> {
    setMsg(null);
    try {
      await op();
      setMsg({ tipo: "exito", texto: exito });
      cargar();
      return true;
    } catch (e) { setMsg({ tipo: "error", texto: mensajeDeError(e) }); return false; }
  }

  const cerrar = () => { setMsg(null); setEdicion(null); };

  return (
    <section className="panel">
      <h2>Ubicaciones</h2>
      <p className="vacio">Dónde está guardado el stock. Solo se vende lo que está en una ubicación que permite la venta; para mover un lote, use «Trasladar» en Existencias.</p>
      {puedeEditar && <div className="acciones"><button className="btn-primary" onClick={() => { setMsg(null); setEdicion("nueva"); }}>Nueva ubicación</button></div>}
      {msg && !edicion && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
      <div className="tabla">
        <table>
          <thead><tr><th>Ubicación</th><th>Tipo</th><th className="num">Unidades</th><th className="num">Lotes</th><th /></tr></thead>
          <tbody>
            {filas.map((u) => (
              <tr key={u.id}>
                <td>{u.nombre}{u.sistema && <span className="badge info">del sistema</span>}{!u.activo && <span className="badge danger">inactiva</span>}</td>
                <td>{TEXTO_TIPO[u.tipo]}<br /><small>{u.permiteVenta ? "Se vende" : "No se vende"}</small></td>
                <td className="num">{u.unidades}</td>
                <td className="num">{u.lotes}</td>
                <td>
                  {puedeEditar && !(u.sistema && !u.permiteVenta) && (
                    <div className="acciones">
                      <button className="btn-secondary btn-sm" onClick={() => { setMsg(null); setEdicion(u); }}>Editar</button>
                      {!u.sistema && (
                        <button className="btn-secondary btn-sm" onClick={() => void hacer(() => api.cambiarActivoUbicacion(u.id, !u.activo), u.activo ? "Ubicación desactivada" : "Ubicación activada")}>
                          {u.activo ? "Desactivar" : "Activar"}
                        </button>
                      )}
                    </div>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {edicion && (
        <Dialogo titulo="Ubicación" alCerrar={cerrar}>
          <FormUbicacion fila={edicion === "nueva" ? null : edicion} msg={msg} hacer={hacer} alCerrar={cerrar} alTerminar={() => setEdicion(null)} />
        </Dialogo>
      )}
    </section>
  );
}

function FormUbicacion({ fila, msg, hacer, alCerrar, alTerminar }: {
  fila: FilaUbicacionAdmin | null; msg: Mensaje; hacer: (op: () => Promise<unknown>, exito: string) => Promise<boolean>; alCerrar: () => void; alTerminar: () => void;
}) {
  const [nombre, setNombre] = useState(fila?.nombre ?? "");
  const [venta, setVenta] = useState(fila?.permiteVenta ?? true);
  const [tipo, setTipo] = useState<TipoUbicacion>(fila?.tipo ?? "GENERAL");
  // El mostrador (ubicación del sistema que vende) no puede dejar de vender; el tipo solo cambia sin stock.
  const ventaFija = !!fila?.sistema || tipo !== "GENERAL";
  const tipoFijo = !!fila?.sistema || (!!fila && fila.unidades > 0);
  const sinCambios = !!fila && nombre.trim() === fila.nombre && venta === fila.permiteVenta && tipo === fila.tipo;

  async function enviar(e: FormEvent) {
    e.preventDefault();
    const n = nombre.trim();
    if (!n) return;
    const ok = fila
      ? await hacer(() => api.editarUbicacion(fila.id, n, tipo, venta), "Ubicación guardada")
      : await hacer(() => api.crearUbicacion(n, tipo, venta), "Ubicación creada");
    if (ok) alTerminar();
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h3>{fila ? `Editar ${fila.nombre}` : "Nueva ubicación"}</h3>
      <label>Nombre (por ejemplo, Bodega o Vitrina)<input data-autofocus value={nombre} onChange={(e) => setNombre(e.target.value)} /></label>
      <label>Tipo
        <select value={tipo} disabled={tipoFijo} onChange={(e) => { const t = e.target.value as TipoUbicacion; setTipo(t); if (t !== "GENERAL") setVenta(false); }}>
          {(Object.keys(TEXTO_TIPO) as TipoUbicacion[]).map((t) => <option key={t} value={t}>{TEXTO_TIPO[t]}</option>)}
        </select>
      </label>
      {tipoFijo && !fila?.sistema && <p className="vacio">Tiene stock: vacíela para cambiar su tipo.</p>}
      <label className="casilla">
        <input type="checkbox" checked={venta} disabled={ventaFija} onChange={(e) => setVenta(e.target.checked)} /> Se vende desde aquí
      </label>
      {tipo !== "GENERAL" && <p className="vacio">La cuarentena y la destrucción nunca venden: allí espera lo que necesita una decisión, como la cadena de frío recibida fuera de temperatura.</p>}
      {fila && fila.unidades > 0 && venta !== fila.permiteVenta && (
        <p className="vacio">{venta ? `Sus ${fila.unidades} unidades pasarán a contar como vendibles.` : `Sus ${fila.unidades} unidades dejarán de contar como vendibles.`}</p>
      )}
      {msg?.tipo === "error" && <p className="error" role="alert">{msg.texto}</p>}
      <div className="fila">
        <button className="btn-primary" disabled={!nombre.trim() || sinCambios}>{fila ? "Guardar" : "Crear"}</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}
