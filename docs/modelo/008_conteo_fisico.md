# Conteo físico

Estado: implementado (migración 008, `src-tauri/src/aplicacion/conteos.rs`, pestaña Conteos). Esquema: [008_conteo_fisico.sql](008_conteo_fisico.sql), que se aplica después de 001 a 007.

## Para qué

Comparar lo que dice el sistema con lo que hay en el estante, por ubicación, y dejar las diferencias registradas como ajustes con su acta. Reemplaza el ajuste uno por uno cuando se revisa una ubicación completa.

## Flujo

1. **Abrir** un conteo en una ubicación. Se listan los lotes con saldo en ella (no anulados y sin libro de control). Solo puede haber un conteo abierto por ubicación.
2. **Anotar** lo contado en cada lote. Se puede agregar un lote que está en el estante aunque el sistema no lo tenga en esa ubicación.
3. **Cerrar** con un motivo general. Para cada lote se toma el saldo de ese momento (`sistema_al_cerrar`) y, si difiere de lo contado, se registra un movimiento `AJUSTE` por la diferencia, con `referencia_tipo = 'CONTEO'`. Todo en una transacción; al final se consulta `v_conteo_descuadre`.
4. O **cancelar** sin tocar el stock.

Comparar al cerrar, y no al abrir, evita que una venta hecha durante el conteo se cuente dos veces. La contrapartida: lo vendido entre que se contó un lote y el cierre aparece como faltante. Se recomienda contar cada ubicación sin vender de ella o cerrar enseguida.

## Reglas

| ID | Regla | Control |
|---|---|---|
| CF-1 | Un conteo abierto por ubicación | BD |
| CF-2 | Conteo cerrado o cancelado: no se edita, ni sus líneas; no se elimina | BD |
| CF-3 | Al cerrar, todas las líneas tienen lo contado | App y Vista |
| CF-4 | Cada diferencia tiene su `AJUSTE` del mismo lote y ubicación, por la diferencia exacta, que apunta al conteo | BD y Vista |
| CF-5 | Tras cerrar, el saldo de cada lote contado es lo contado | Vista |
| CF-6 | Los productos con libro de control no entran (su stock se mueve con los libros, fuera del alcance actual) | App |

## Pruebas

En Rust (`conteos.rs`): apertura con los lotes de la ubicación, un solo conteo abierto, cierre con sobrantes y faltantes, venta durante el conteo, cancelación, y que lo cerrado no cambie.
