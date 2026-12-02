import { useCallback, useEffect, useState, type FormEvent } from "react";
import { api, mensajeDeError, type FilaRol, type FilaUsuario, type UsuarioNuevo, type UsuarioSesion } from "./api";

/** Administración de usuarios. Cada acción exige su permiso en el backend; aquí solo se oculta lo que no corresponde. */
export default function Usuarios({ yo }: { yo: UsuarioSesion }) {
  const [usuarios, setUsuarios] = useState<FilaUsuario[]>([]);
  const [roles, setRoles] = useState<FilaRol[]>([]);
  const [editando, setEditando] = useState<FilaUsuario | null>(null);
  const [error, setError] = useState("");
  const [aviso, setAviso] = useState("");

  const cargar = useCallback(() => {
    Promise.all([api.listarUsuarios(), api.listarRoles()])
      .then(([u, r]) => { setUsuarios(u); setRoles(r.filter((x) => x.activo)); })
      .catch((e) => setError(mensajeDeError(e)));
  }, []);
  useEffect(cargar, [cargar]);

  /** Ejecuta una acción, muestra su resultado y recarga la lista. Devuelve si salió bien. */
  async function hacer(accion: () => Promise<unknown>, exito: string): Promise<boolean> {
    setError(""); setAviso("");
    try { await accion(); setAviso(exito); cargar(); return true; }
    catch (e) { setError(mensajeDeError(e)); return false; }
  }

  return (
    <div className="venta">
      <section className="panel">
        <h2>Usuarios</h2>
        {error && <p className="error">{error}</p>}
        {aviso && <p className="exito">{aviso}</p>}
        <table>
          <tbody>
            {usuarios.map((u) => (
              <tr key={u.id} style={u.activo ? undefined : { opacity: 0.55 }}>
                <td>
                  {u.nombre}{u.id === yo.id && " (usted)"}<br />
                  <small>
                    {u.login ?? "sin acceso"} · {roles.find((r) => r.codigo === u.rol)?.nombre ?? u.rol}
                    {u.bloqueado ? " · bloqueado" : ""}{u.activo ? "" : " · inactivo"}
                    {u.ultimoAcceso ? ` · último acceso ${u.ultimoAcceso} UTC` : ""}
                  </small>
                </td>
                <td><button onClick={() => { setEditando(u); setError(""); setAviso(""); }}>Editar</button></td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
      <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
        {editando && (
          <Edicion
            key={editando.id}
            u={editando}
            esYo={editando.id === yo.id}
            puedeRestablecer={yo.permisos.includes("usuarios.restablecer_clave")}
            roles={roles}
            hacer={hacer}
            alCerrar={() => setEditando(null)}
          />
        )}
        <NuevoUsuario roles={roles} alCrear={(u) => hacer(() => api.crearUsuario(u), `Usuario ${u.nombre} creado`)} />
      </div>
    </div>
  );
}

interface PropsEdicion {
  u: FilaUsuario;
  esYo: boolean;
  puedeRestablecer: boolean;
  roles: FilaRol[];
  hacer: (accion: () => Promise<unknown>, exito: string) => Promise<boolean>;
  alCerrar: () => void;
}

function Edicion({ u, esYo, puedeRestablecer, roles, hacer, alCerrar }: PropsEdicion) {
  const [rol, setRol] = useState(u.rol);
  const [matricula, setMatricula] = useState(u.matriculaProfesional ?? "");
  const [temporal, setTemporal] = useState("");

  return (
    <section className="panel">
      <h2>{u.nombre}</h2>
      {!esYo && (
        <>
          <label>Rol
            <select value={rol} onChange={(e) => setRol(e.target.value)}>
              {roles.map((r) => <option key={r.codigo} value={r.codigo}>{r.nombre}</option>)}
              {!roles.some((r) => r.codigo === u.rol) && <option value={u.rol}>{u.rol}</option>}
            </select>
          </label>
          <label>Matrícula profesional<input value={matricula} onChange={(e) => setMatricula(e.target.value)} /></label>
          <button
            disabled={rol === u.rol && matricula.trim() === (u.matriculaProfesional ?? "")}
            onClick={() => hacer(() => api.cambiarRolUsuario(u.id, rol, matricula.trim() || undefined), `Rol de ${u.nombre} actualizado`)}
          >Guardar rol</button>
          <button onClick={async () => { if (await hacer(() => api.cambiarEstadoUsuario(u.id, !u.activo), `${u.nombre}: ${u.activo ? "desactivado" : "activado"}`)) alCerrar(); }}>
            {u.activo ? "Desactivar usuario" : "Activar usuario"}
          </button>
        </>
      )}
      {esYo && <p className="vacio">No puede cambiar su propio rol ni desactivarse; pídalo a otro administrador.</p>}
      {puedeRestablecer && u.login && (
        <>
          <label>Contraseña temporal<input type="password" value={temporal} onChange={(e) => setTemporal(e.target.value)} autoComplete="new-password" /></label>
          <button
            disabled={!temporal}
            onClick={async () => { if (await hacer(() => api.restablecerClaveUsuario(u.id, temporal), `Contraseña de ${u.nombre} restablecida; deberá cambiarla al entrar`)) setTemporal(""); }}
          >Restablecer contraseña</button>
        </>
      )}
      <button onClick={alCerrar}>Cerrar</button>
    </section>
  );
}

function NuevoUsuario({ roles, alCrear }: { roles: FilaRol[]; alCrear: (u: UsuarioNuevo) => Promise<boolean> }) {
  const [f, setF] = useState({ nombre: "", login: "", rol: "CAJERO", claveTemporal: "", matricula: "" });
  const campo = (k: keyof typeof f) => ({ value: f[k], onChange: (e: { target: { value: string } }) => setF({ ...f, [k]: e.target.value }) });

  async function enviar(e: FormEvent) {
    e.preventDefault();
    const ok = await alCrear({ nombre: f.nombre.trim(), login: f.login.trim(), rol: f.rol, claveTemporal: f.claveTemporal, matriculaProfesional: f.matricula.trim() || undefined });
    if (ok) setF({ ...f, nombre: "", login: "", claveTemporal: "", matricula: "" });
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h2>Nuevo usuario</h2>
      <label>Nombre completo<input {...campo("nombre")} /></label>
      <label>Usuario<input {...campo("login")} autoComplete="off" /></label>
      <label>Rol
        <select {...campo("rol")}>{roles.map((r) => <option key={r.codigo} value={r.codigo}>{r.nombre}</option>)}</select>
      </label>
      <label>Matrícula profesional (opcional)<input {...campo("matricula")} /></label>
      <label>Contraseña temporal<input type="password" {...campo("claveTemporal")} autoComplete="new-password" /></label>
      <p className="vacio">El usuario deberá cambiarla en su primer ingreso.</p>
      <button className="cobrar" disabled={!f.nombre.trim() || !f.login.trim() || !f.claveTemporal}>Crear usuario</button>
    </form>
  );
}
