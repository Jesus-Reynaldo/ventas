import { useState } from "react";
import Caja from "./Caja";
import Productos from "./Productos";
import Venta from "./Venta";
import "./App.css";

export default function App() {
  const [vista, setVista] = useState<"venta" | "productos" | "caja">("venta");
  return (
    <main className="container">
      <nav>
        <button className={vista === "venta" ? "activo" : ""} onClick={() => setVista("venta")}>Venta</button>
        <button className={vista === "caja" ? "activo" : ""} onClick={() => setVista("caja")}>Caja</button>
        <button className={vista === "productos" ? "activo" : ""} onClick={() => setVista("productos")}>Productos</button>
      </nav>
      {vista === "venta" ? <Venta /> : vista === "caja" ? <Caja /> : <Productos />}
    </main>
  );
}
