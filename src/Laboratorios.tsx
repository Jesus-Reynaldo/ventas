import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Dialogo, Maestro } from "./ui";
import { api, mensajeDeError, type FilaLaboratorio, type FilaLinea, type UsuarioSesion } from "./api";

type Mensaje = { tipo: "error" | "exito"; texto: string } | null;

/** Qué nombre se está escribiendo en el diálogo: un laboratorio o una línea, nuevos o existentes. */
type Edicion =
  | { tipo: "laboratorio"; lab?: FilaLaboratorio }
  | { tipo: "linea"; lab: FilaLaboratorio; linea?: FilaLinea };

export default function Laboratorios({ yo }: { yo: UsuarioSesion }) {
  const puedeEditar = yo.permisos.includes("catalogo.editar");
  const [inactivos, setInactivos] = useState(false);
  const [labs, setLabs] = useState<FilaLaboratorio[]>([]);
  const [elegidoId, setElegidoId] = useState<number | null>(null);
  const [edicion, setEdicion] = useState<Edicion | null>(null);
  const [msg, setMsg] = useState<Mensaje>(null);

  const cargar = useCallback(() => {
    api.listarLaboratorios(inactivos).then(setLabs).catch((e) => setMsg({ tipo: "error", texto: mensajeDeError(e) }));
  }, [inactivos]);
  useEffect(cargar, [cargar]);

  const elegido = labs.find((l) => l.laboratorioId === elegidoId) ?? null;

  async function hacer(op: () => Promise<unknown>, exito: string): Promise<boolean> {
    setMsg(null);
    try {
      await op();
      setMsg({ tipo: "exito", texto: exito });
      cargar();
      return true;
    } catch (e) { setMsg({ tipo: "error", texto: mensajeDeError(e) }); return false; }
  }

  return (
    <>
      <Maestro
        hayDetalle={!!elegido}
        alVolver={() => setElegidoId(null)}
        lista={
          <section className="panel">
            <h2>Laboratorios</h2>
            <label className="casilla">
              <input type="checkbox" checked={inactivos} onChange={(e) => setInactivos(e.target.checked)} /> Ver también los inactivos
            </label>
            {puedeEditar && <button className="btn-primary" onClick={() => { setMsg(null); setEdicion({ tipo: "laboratorio" }); }}>Nuevo laboratorio</button>}
            {msg && !edicion && !elegido && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
            {labs.length === 0 ? <p className="vacio">No hay laboratorios. Cree el primero para agrupar los productos.</p> : (
              <ul className="resultados">
                {labs.map((l) => (
                  <li key={l.laboratorioId}>
                    <button className={elegidoId === l.laboratorioId ? "activo" : ""} onClick={() => { setMsg(null); setElegidoId(l.laboratorioId); }}>
                      <span>{l.nombre}</span>
                      <small>{l.productos} producto(s) · {l.lineas.length} línea(s){!l.activo && <span className="badge danger">inactivo</span>}</small>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        }
        detalle={
          !elegido ? <section className="panel"><p className="vacio">Elija un laboratorio para ver sus líneas.</p></section> : (
            <>
              <section className="panel">
                <h2>{elegido.nombre}{!elegido.activo && <span className="badge danger">inactivo</span>}</h2>
                <p className="vacio">{elegido.productos} producto(s). Los productos se asignan a un laboratorio desde la pantalla Productos.</p>
                {msg && !edicion && <p className={msg.tipo} role={msg.tipo === "error" ? "alert" : "status"}>{msg.texto}</p>}
                {puedeEditar && (
                  <div className="acciones">
                    <button className="btn-secondary" onClick={() => { setMsg(null); setEdicion({ tipo: "laboratorio", lab: elegido }); }}>Cambiar nombre</button>
                    <button className={elegido.activo ? "btn-danger" : "btn-secondary"}
                      onClick={() => void hacer(() => api.cambiarActivoLaboratorio(elegido.laboratorioId, !elegido.activo), elegido.activo ? "Laboratorio desactivado" : "Laboratorio activado")}>
                      {elegido.activo ? "Desactivar" : "Activar"}
                    </button>
                  </div>
                )}
              </section>
              <section className="panel">
                <h3>Líneas</h3>
                {elegido.lineas.length === 0 ? <p className="vacio">Sin líneas. Son opcionales: sirven para agrupar productos del laboratorio en reportes.</p> : (
                  <div className="tabla">
                    <table>
                      <thead><tr><th>Línea</th><th className="num">Productos</th><th /></tr></thead>
                      <tbody>
                        {elegido.lineas.map((li) => (
                          <tr key={li.lineaId}>
                            <td>{li.nombre}{!li.activo && <span className="badge danger">inactiva</span>}</td>
                            <td className="num">{li.productos}</td>
                            <td>
                              {puedeEditar && (
                                <div className="acciones">
                                  <button className="btn-secondary btn-sm" onClick={() => { setMsg(null); setEdicion({ tipo: "linea", lab: elegido, linea: li }); }}>Cambiar nombre</button>
                                  <button className="btn-secondary btn-sm" onClick={() => void hacer(() => api.cambiarActivoLinea(li.lineaId, !li.activo), li.activo ? "Línea desactivada" : "Línea activada")}>
                                    {li.activo ? "Desactivar" : "Activar"}
                                  </button>
                                </div>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
                {puedeEditar && elegido.activo && <button onClick={() => { setMsg(null); setEdicion({ tipo: "linea", lab: elegido }); }}>Nueva línea</button>}
              </section>
            </>
          )
        }
      />
      {edicion && (
        <Dialogo titulo="Nombre" alCerrar={() => { setMsg(null); setEdicion(null); }}>
          <FormNombre edicion={edicion} msg={msg} hacer={hacer} alCerrar={() => { setMsg(null); setEdicion(null); }} alTerminar={() => setEdicion(null)} />
        </Dialogo>
      )}
    </>
  );
}

function FormNombre({ edicion, msg, hacer, alCerrar, alTerminar }: {
  edicion: Edicion; msg: Mensaje; hacer: (op: () => Promise<unknown>, exito: string) => Promise<boolean>; alCerrar: () => void; alTerminar: () => void;
}) {
  const actual = edicion.tipo === "laboratorio" ? edicion.lab?.nombre : edicion.linea?.nombre;
  const [nombre, setNombre] = useState(actual ?? "");
  const esNuevo = actual === undefined;
  const titulo = edicion.tipo === "laboratorio"
    ? (esNuevo ? "Nuevo laboratorio" : "Cambiar nombre del laboratorio")
    : (esNuevo ? `Nueva línea de ${edicion.lab.nombre}` : "Cambiar nombre de la línea");

  async function enviar(e: FormEvent) {
    e.preventDefault();
    const n = nombre.trim();
    if (!n) return;
    let op: () => Promise<unknown>;
    if (edicion.tipo === "laboratorio") {
      const lab = edicion.lab;
      op = lab ? () => api.renombrarLaboratorio(lab.laboratorioId, n) : () => api.crearLaboratorio(n);
    } else {
      const { lab, linea } = edicion;
      op = linea ? () => api.renombrarLinea(linea.lineaId, n) : () => api.crearLinea(lab.laboratorioId, n);
    }
    if (await hacer(op, esNuevo ? "Guardado" : "Nombre cambiado")) alTerminar();
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h3>{titulo}</h3>
      <label>Nombre<input data-autofocus value={nombre} onChange={(e) => setNombre(e.target.value)} /></label>
      {msg?.tipo === "error" && <p className="error" role="alert">{msg.texto}</p>}
      <div className="fila">
        <button className="btn-primary" disabled={!nombre.trim() || nombre.trim() === actual}>{esNuevo ? "Crear" : "Guardar"}</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}
