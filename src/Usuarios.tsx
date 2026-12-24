import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Dialogo, Maestro } from "./ui";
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

  const [creando, setCreando] = useState(false);
  const limpiar = () => { setError(""); setAviso(""); };

  return (
    <>
      <Maestro
        hayDetalle={!!editando}
        alVolver={() => setEditando(null)}
        lista={
          <section className="panel">
            <h2>Usuarios</h2>
            <button className={editando ? "" : "btn-primary"} onClick={() => { limpiar(); setCreando(true); }}>Nuevo usuario</button>
            {error && !creando && <p className="error" role="alert">{error}</p>}
            {aviso && <p className="exito" role="status">{aviso}</p>}
            <ul className="resultados">
              {usuarios.map((u) => (
                <li key={u.id}>
                  <button className={editando?.id === u.id ? "activo" : ""} onClick={() => { setEditando(u); limpiar(); }}>
                    <span>{u.nombre}{u.id === yo.id && " (usted)"}</span>
                    <span>{u.bloqueado && <span className="badge danger">bloqueado</span>}{!u.activo && <span className="badge danger">inactivo</span>}</span>
                    <small>
                      {u.login ?? "sin acceso"} · {roles.find((r) => r.codigo === u.rol)?.nombre ?? u.rol}
                      {u.ultimoAcceso ? ` · último acceso ${fechaLocal(u.ultimoAcceso)}` : ""}
                    </small>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        }
        detalle={editando ? (
          <Edicion
            key={editando.id}
            u={editando}
            esYo={editando.id === yo.id}
            puedeRestablecer={yo.permisos.includes("usuarios.restablecer_clave")}
            roles={roles}
            hacer={hacer}
            alCerrar={() => setEditando(null)}
          />
        ) : <section className="panel"><p className="vacio">Elija un usuario para editarlo.</p></section>}
      />
      {creando && (
        <Dialogo titulo="Nuevo usuario" alCerrar={() => { setCreando(false); setError(""); }}>
          <NuevoUsuario roles={roles} error={error} alCerrar={() => { setCreando(false); setError(""); }}
            alCrear={async (u) => { const ok = await hacer(() => api.crearUsuario(u), `Usuario ${u.nombre} creado`); if (ok) setCreando(false); return ok; }} />
        </Dialogo>
      )}
    </>
  );
}

/** La base guarda UTC (`AAAA-MM-DD HH:MM:SS`); se muestra en la hora de la PC. */
function fechaLocal(utc: string): string {
  return new Date(utc.replace(" ", "T") + "Z").toLocaleString("es-BO", { dateStyle: "short", timeStyle: "short" });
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
    <>
      <div className="cabecera">
        <h2>{u.nombre}</h2>
        <button className="btn-secondary btn-sm" onClick={alCerrar}>✕ Cerrar</button>
      </div>

      <section className="panel">
        <h3>Rol y permisos</h3>
        {esYo ? <p className="vacio">No puede cambiar su propio rol ni desactivarse; pídalo a otro administrador.</p> : (
          <>
            <div className="dos-campos">
              <label>Rol
                <select value={rol} onChange={(e) => setRol(e.target.value)}>
                  {roles.map((r) => <option key={r.codigo} value={r.codigo}>{r.nombre}</option>)}
                  {!roles.some((r) => r.codigo === u.rol) && <option value={u.rol}>{u.rol}</option>}
                </select>
              </label>
              <label>Matrícula profesional<input value={matricula} onChange={(e) => setMatricula(e.target.value)} /></label>
            </div>
            <button
              className="btn-primary"
              disabled={rol === u.rol && matricula.trim() === (u.matriculaProfesional ?? "")}
              onClick={() => hacer(() => api.cambiarRolUsuario(u.id, rol, matricula.trim() || undefined), `Rol de ${u.nombre} actualizado`)}
            >Guardar rol</button>
          </>
        )}
      </section>

      {puedeRestablecer && u.login && (
        <section className="panel">
          <h3>Seguridad</h3>
          <label>Contraseña temporal<input type="password" value={temporal} onChange={(e) => setTemporal(e.target.value)} autoComplete="new-password" /></label>
          <button
            disabled={!temporal}
            onClick={async () => { if (await hacer(() => api.restablecerClaveUsuario(u.id, temporal), `Contraseña de ${u.nombre} restablecida; deberá cambiarla al entrar`)) setTemporal(""); }}
          >Restablecer contraseña</button>
        </section>
      )}

      {!esYo && (
        <section className={`panel ${u.activo ? "zona-peligro" : ""}`}>
          <h3>{u.activo ? "Zona de peligro" : "Usuario inactivo"}</h3>
          <p className="vacio">{u.activo ? "Un usuario desactivado no puede iniciar sesión." : "Actívelo para que vuelva a entrar."}</p>
          <button className={u.activo ? "btn-danger" : "btn-secondary"} onClick={async () => { if (await hacer(() => api.cambiarEstadoUsuario(u.id, !u.activo), `${u.nombre}: ${u.activo ? "desactivado" : "activado"}`)) alCerrar(); }}>
            {u.activo ? "Desactivar usuario" : "Activar usuario"}
          </button>
        </section>
      )}
    </>
  );
}

function NuevoUsuario({ roles, error, alCrear, alCerrar }: { roles: FilaRol[]; error: string; alCrear: (u: UsuarioNuevo) => Promise<boolean>; alCerrar: () => void }) {
  const [f, setF] = useState({ nombre: "", login: "", rol: "CAJERO", claveTemporal: "", matricula: "" });
  const campo = (k: keyof typeof f) => ({ value: f[k], onChange: (e: { target: { value: string } }) => setF({ ...f, [k]: e.target.value }) });

  async function enviar(e: FormEvent) {
    e.preventDefault();
    await alCrear({ nombre: f.nombre.trim(), login: f.login.trim(), rol: f.rol, claveTemporal: f.claveTemporal, matriculaProfesional: f.matricula.trim() || undefined });
  }

  return (
    <form className="panel" onSubmit={enviar}>
      <h2>Nuevo usuario</h2>
      <label>Nombre completo<input data-autofocus {...campo("nombre")} /></label>
      <label>Usuario<input {...campo("login")} autoComplete="off" /></label>
      <label>Rol
        <select {...campo("rol")}>{roles.map((r) => <option key={r.codigo} value={r.codigo}>{r.nombre}</option>)}</select>
      </label>
      <label>Matrícula profesional (opcional)<input {...campo("matricula")} /></label>
      <label>Contraseña temporal<input type="password" {...campo("claveTemporal")} autoComplete="new-password" /></label>
      <p className="vacio">El usuario deberá cambiarla en su primer ingreso.</p>
      {error && <p className="error" role="alert">{error}</p>}
      <div className="fila">
        <button className="btn-primary" disabled={!f.nombre.trim() || !f.login.trim() || !f.claveTemporal}>Crear usuario</button>
        <button type="button" onClick={alCerrar}>Cancelar</button>
      </div>
    </form>
  );
}
