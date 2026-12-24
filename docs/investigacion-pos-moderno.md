# Cómo es un sistema de ventas moderno y qué aplicar aquí

Investigación del 2026-12-24. Compara prácticas de puntos de venta (POS) actuales con lo que tiene `ventas` en `main`. Es una propuesta: no se cambió código.

## Qué tan firmes son las fuentes

No hay un estándar de diseño de POS. Lo mejor encontrado es documentación de productos (Odoo, Shopify, Lightspeed) y, para farmacia, páginas de proveedores, que describen sus propias funciones. No se encontró una guía oficial de estructura para Tauri + React. Las recomendaciones de este documento son un criterio propio apoyado en esas fuentes, y falta validarlas con quien atiende el mostrador.

## 1. Qué hacen los sistemas actuales

| Práctica | Fuente |
| --- | --- |
| Pantalla de venta dividida en selector de productos, carrito y acciones | [Odoo, flujo de trabajo](https://www.odoo.com/documentation/20.0/applications/sales/point_of_sale/use.html) |
| Varios pedidos abiertos: apartar el actual, atender otro y volver | [Odoo](https://www.odoo.com/documentation/20.0/applications/sales/point_of_sale/use.html), [atajos de Lightspeed X](https://x-series-support.lightspeedhq.com/hc/en-us/articles/25534134339867-Sell-screen-keyboard-shortcuts-on-desktop) |
| Pantalla de cobro propia: medio, monto recibido y confirmar | [Odoo](https://www.odoo.com/documentation/20.0/applications/sales/point_of_sale/use.html) |
| Escanear agrega el producto directamente al carrito | [Odoo, códigos de barras](https://www.odoo.com/documentation/18.0/applications/sales/point_of_sale/shop/barcode.html) |
| Accesos rápidos configurables a los productos frecuentes | [Shopify, smart grid](https://help.shopify.com/en/manual/sell-in-person/getting-started/smart-grid) |
| Atajos de teclado; cada producto asigna las teclas a su manera | [Lightspeed](https://retail-support.lightspeedhq.com/hc/en-us/articles/228839547-Keyboard-shortcuts), [Shopify](https://help.shopify.com/en/manual/sell-in-person/getting-started/keyboard-shortcuts), [LS Retail](https://help.lsretail.com/lscentral210/Content/LS-Retail/POS/Interface/Keyboard-Shortcuts-On-POS.htm) |
| Zona de pago separada de la selección de productos | [FinalPOS](https://finalpos.com/blog/7-key-principles-of-effective-pos-system-design) |
| Farmacia: buscar por principio activo y ofrecer el genérico equivalente; FEFO y avisos de vencimiento | [PharmacyPlus](https://pharmacyplus.tech/en/prescription-dispensing-software), [GPOS](https://gposs.com/pharmacy-pos-software/), [Netstech](https://netstech.net/our-apps/medical-store-pos/) |
| Lector tipo teclado: escucha global, distinguir por la velocidad de las teclas y el Enter final | [Zebra](https://developer.zebra.com/blog/listening-keypress-events-datawedge), [onScan.js](https://www.npmjs.com/package/onscan.js) |

## 2. Qué tiene la app y qué le falta

| Tema | Hoy | Efecto en el mostrador |
| --- | --- | --- |
| Carrito al cambiar de pestaña | `App.tsx` desmonta `Venta`, y el carrito vive en su estado | **Se pierde la venta a medio armar** al ir a consultar existencias |
| Lector de códigos | Solo con el cursor en el buscador; Enter usa los resultados que haya en ese momento | Puede no leer, o agregar otro producto si la búsqueda anterior llega tarde |
| Venta en espera | No existe | El cliente que vuelve por algo más detiene la fila |
| Atajos de teclado | Solo Enter en el buscador | Hay que usar el ratón para cobrar |
| Búsqueda | Nombre comercial, código interno y código de barras | No se encuentra por principio activo, aunque el esquema ya tiene `principio_activo` |
| Cobro | En la misma columna que el carrito | Con muchas líneas compite por el espacio |
| Productos frecuentes | Lista de hasta 30, por orden alfabético | Los más vendidos no están a un clic |

Lo que ya coincide: dos zonas (productos y carrito), FEFO, botón de cobro con el total, pago por varios medios en el backend, temas y tamaños.

## 3. Pantalla de venta propuesta

```
┌──────┬────────────────────────────────────────┬──────────────────────┐
│ Menú │ [ F2  Buscar o escanear…             ] │ Venta   Espera (1) F4│
│      │ Frecuentes: [Paracet.] [Ibupr.] [Sales]│ Producto   Cant  Imp.│
│      │                                        │ …                    │
│      │ Resultados                             │ …                    │
│      │  Nombre · presentación        Bs  stock│ ──────────────────── │
│      │  principio activo · vence              │ TOTAL       Bs 45.50 │
│      │                                        │ [   Cobrar  F9     ] │
└──────┴────────────────────────────────────────┴──────────────────────┘
```

- **Cobrar** abre un diálogo (`Dialogo`, ya existe) con medio de pago, recibido, vuelto y confirmar.
- **Atajos:** F2 buscar, F4 poner en espera, F9 cobrar, Esc cerrar. Se evitan F5 y F12, que el navegador interno usa para recargar y abrir herramientas.
- El menú lateral se mantiene, para no cambiar la navegación ya aprendida.

## 4. Estructura del código

Hoy `src/` es plano: un archivo por pantalla, `api.ts` con todas las llamadas (436 líneas) y `Compras.tsx` con 476. En el backend, `comandos.rs` reúne todos los comandos (896 líneas). Las plantillas actuales agrupan [por función](https://dev.to/matkarimov099/feature-based-react-architecture-that-actually-scales-fe4):

```
src/
  app/          App, navegación, sesión
  compartido/   ui.tsx, formato de dinero, errores
  funciones/
    venta/      Venta, Carrito, Cobro, useCarrito, api
    caja/  devoluciones/  productos/  existencias/  compras/  admin/
src-tauri/src/comandos/   un módulo por función
```

- Mover archivos no cambia nada visible. Conviene hacerlo por partes, empezando por Venta, que se va a tocar de todos modos.
- **React Router:** el plan original lo preveía. Con un menú de ocho pantallas no hace falta todavía, y no resuelve por sí solo la pérdida del carrito.
- **TanStack Query:** útil para datos remotos con caché; con SQLite local aporta poco. No añadirlo por ahora.
- **Pruebas del frontend:** `vitest`, previsto en el plan, para el carrito y la detección del lector.

## 5. Orden sugerido

| Paso | Cambio | Toca Rust |
| --- | --- | --- |
| 1 | Conservar el carrito al cambiar de pestaña (estado por encima de `Venta`) | No |
| 2 | Lector: buscar el código exacto al recibir Enter, descartar respuestas atrasadas y escuchar aunque el foco esté fuera | No |
| 3 | Atajos F2, F4, F9 y diálogo de cobro | No |
| 4 | Venta en espera (en memoria; no reserva stock y se pierde al cerrar la app) | No |
| 5 | Ordenar `src/` por función | No |
| 6 | Buscar por principio activo, con pantalla para asignarlo a cada producto | Sí |
| 7 | Accesos a productos frecuentes | Sí |

Los pasos 1 y 2 son correcciones y conviene hacerlos antes de usar la app en mostrador. Ofrecer genéricos equivalentes necesita la conformidad del regente.

## Por confirmar con quien atiende

- ¿Se usa lector de códigos? ¿Qué modelo y qué sufijo envía?
- ¿Se trabaja con teclado, ratón o pantalla táctil?
- ¿Cuántas veces al día se deja una venta a medias?
