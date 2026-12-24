import { useState, type FormEvent } from "react";
import { api, mensajeDeError, type UsuarioSesion } from "./api";

interface Props {
  farmacia: string;
  requiereAsistente: boolean;
  alEntrar: (u: UsuarioSesion) => void;
}

/** Primer arranque (asistente) o inicio de sesión, según lo que diga el backend. */
export default function Acceso({ farmacia, requiereAsistente, alEntrar }: Props) {
  return requiereAsistente ? <Asistente alEntrar={alEntrar} /> : <Login farmacia={farmacia} alEntrar={alEntrar} />;
}

function Login({ farmacia, alEntrar }: { farmacia: string; alEntrar: (u: UsuarioSesion) => void }) {
  const [login, setLogin] = useState("");
  const [clave, setClave] = useState("");
  const [error, setError] = useState("");
  const [ocupado, setOcupado] = useState(false);

  async function enviar(e: FormEvent) {
    e.preventDefault();
    setError("");
    setOcupado(true);
    try { alEntrar(await api.iniciarSesion(login.trim(), clave)); }
    catch (err) { setError(mensajeDeError(err)); setClave(""); }
    finally { setOcupado(false); }
  }

  return (
    <form className="panel acceso" onSubmit={enviar}>
      <header>
        <h2>{farmacia || "Ventas"}</h2>
        <p>Sistema de gestión farmacéutica</p>
      </header>
      <label>Usuario<input value={login} onChange={(e) => setLogin(e.target.value)} autoFocus autoComplete="username" /></label>
      <label>Contraseña<input type="password" value={clave} onChange={(e) => setClave(e.target.value)} autoComplete="current-password" /></label>
      {error && <p className="error" role="alert">{error}</p>}
      <button className="btn-primary" disabled={ocupado || !login.trim() || !clave}>Entrar</button>
    </form>
  );
}

function Asistente({ alEntrar }: { alEntrar: (u: UsuarioSesion) => void }) {
  const [f, setF] = useState({ nombreFarmacia: "", direccion: "", ciudad: "", telefono: "", nombreAdministrador: "", login: "", clave: "", repetir: "" });
  const [error, setError] = useState("");
  const [ocupado, setOcupado] = useState(false);
  const campo = (k: keyof typeof f) => ({ value: f[k], onChange: (e: { target: { value: string } }) => setF({ ...f, [k]: e.target.value }) });
  const vacioANada = (t: string) => t.trim() || undefined;

  async function enviar(e: FormEvent) {
    e.preventDefault();
    if (f.clave !== f.repetir) { setError("Las contraseñas no coinciden"); return; }
    setError("");
    setOcupado(true);
    try {
      alEntrar(await api.asistenteInicial({
        nombreFarmacia: f.nombreFarmacia.trim(), direccion: vacioANada(f.direccion), ciudad: vacioANada(f.ciudad), telefono: vacioANada(f.telefono),
        nombreAdministrador: f.nombreAdministrador.trim(), login: f.login.trim(), clave: f.clave,
      }));
    } catch (err) { setError(mensajeDeError(err)); }
    finally { setOcupado(false); }
  }

  return (
    <form className="panel acceso ancho" onSubmit={enviar}>
      <h2>Configuración inicial</h2>
      <div className="dos-campos">
      <div className="pila">
      <h3>Farmacia</h3>
      <label>Nombre comercial<input {...campo("nombreFarmacia")} autoFocus /></label>
      <label>Dirección<input {...campo("direccion")} /></label>
      <label>Ciudad<input {...campo("ciudad")} /></label>
      <label>Teléfono<input {...campo("telefono")} /></label>
      </div>
      <div className="pila">
      <h3>Administrador</h3>
      <label>Nombre completo<input {...campo("nombreAdministrador")} /></label>
      <label>Usuario<input {...campo("login")} autoComplete="username" /></label>
      <label>Contraseña<input type="password" {...campo("clave")} autoComplete="new-password" /></label>
      <label>Repetir contraseña<input type="password" {...campo("repetir")} autoComplete="new-password" /></label>
      </div>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      <button className="btn-primary" disabled={ocupado || !f.nombreFarmacia.trim() || !f.nombreAdministrador.trim() || !f.login.trim() || !f.clave}>Crear y entrar</button>
    </form>
  );
}

/** Obligatorio cuando el administrador restableció la contraseña (U8): no se usa nada más hasta cambiarla. */
export function CambiarClave({ alCambiar, alSalir }: { alCambiar: (u: UsuarioSesion) => void; alSalir: () => void }) {
  const [actual, setActual] = useState("");
  const [nueva, setNueva] = useState("");
  const [repetir, setRepetir] = useState("");
  const [error, setError] = useState("");
  const [ocupado, setOcupado] = useState(false);

  async function enviar(e: FormEvent) {
    e.preventDefault();
    if (nueva !== repetir) { setError("Las contraseñas no coinciden"); return; }
    setError("");
    setOcupado(true);
    try { alCambiar(await api.cambiarClave(actual, nueva)); }
    catch (err) { setError(mensajeDeError(err)); }
    finally { setOcupado(false); }
  }

  return (
    <form className="panel acceso" onSubmit={enviar}>
      <h2>Cambie su contraseña</h2>
      <p>La contraseña actual es temporal. Elija una nueva para continuar.</p>
      <label>Contraseña actual<input type="password" value={actual} onChange={(e) => setActual(e.target.value)} autoFocus autoComplete="current-password" /></label>
      <label>Contraseña nueva<input type="password" value={nueva} onChange={(e) => setNueva(e.target.value)} autoComplete="new-password" /></label>
      <label>Repetir contraseña nueva<input type="password" value={repetir} onChange={(e) => setRepetir(e.target.value)} autoComplete="new-password" /></label>
      {error && <p className="error" role="alert">{error}</p>}
      <button className="btn-primary" disabled={ocupado || !actual || !nueva}>Cambiar contraseña</button>
      <button type="button" onClick={alSalir}>Salir</button>
    </form>
  );
}
