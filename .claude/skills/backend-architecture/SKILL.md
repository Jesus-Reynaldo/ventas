---
name: backend-architecture
description: Arquitectura backend: escalabilidad, persistencia, patrones de diseño, buenas prácticas y código limpio. Usar al diseñar, revisar o refactorizar APIs, servicios y modelos de datos.
---

# Backend Architecture

Guía para diseñar, revisar y refactorizar backends. Independiente del lenguaje (PHP/Symfony, Node/NestJS, Java/Spring, .NET, etc.). Responder en el idioma del usuario.

## Flujo de trabajo

1. **Entender el contexto antes de recomendar**: dominio, carga esperada (RPS, volumen de datos), equipo, stack existente, restricciones (tiempo, infraestructura). Si falta algo crítico, preguntar una vez; si no, declarar los supuestos.
2. **Leer el código existente** (estructura de carpetas, entidades, controladores, repositorios) antes de proponer cambios. Respetar las convenciones del proyecto salvo que sean la causa del problema.
3. **Proponer lo más simple que cumpla los requisitos.** Empezar por un monolito modular bien estructurado; justificar explícitamente cualquier microservicio, cola o caché añadida.
4. **Explicar trade-offs**: para cada decisión importante, indicar alternativa descartada y por qué.
5. **Entregar cambios incrementales** y reversibles (migraciones por pasos, feature flags), no reescrituras.

## 1. Estructura y capas

- Separar: **presentación** (controladores/DTOs) → **aplicación** (casos de uso/servicios) → **dominio** (entidades, reglas) → **infraestructura** (BD, HTTP externo, colas).
- Dependencias apuntan hacia el dominio (inversión de dependencias). El dominio no conoce frameworks ni ORM cuando el costo lo justifique.
- Organizar por **módulo/feature** (`orders/`, `billing/`), no solo por tipo técnico (`controllers/`, `services/`).
- Controladores delgados: validar entrada, llamar un caso de uso, mapear respuesta. Sin lógica de negocio.
- Arquitecturas de referencia: Layered, Hexagonal (Ports & Adapters), Clean Architecture, Modular Monolith. Elegir según complejidad real; evitar over-engineering en CRUD simples.

## 2. Principios y código limpio

- **SOLID**: una responsabilidad por clase; extender sin modificar; depender de abstracciones; interfaces pequeñas.
- **DRY con criterio**: duplicar dos veces es tolerable; abstraer a la tercera. Evitar abstracciones prematuras.
- **KISS / YAGNI**: no construir para requisitos hipotéticos.
- Nombres que revelan intención; funciones cortas con un solo nivel de abstracción; pocos parámetros (usar objetos de valor/DTOs).
- Evitar: números/strings mágicos, flags booleanos que cambian el comportamiento, funciones con efectos secundarios ocultos, comentarios que explican código confuso (mejor refactorizar).
- Manejo de errores explícito: excepciones de dominio tipadas, nunca tragar errores en silencio, no usar excepciones para flujo normal.
- Inmutabilidad y value objects para conceptos como dinero, email, rangos de fechas.
- Tests: pirámide (muchos unitarios sobre dominio, algunos de integración con BD real/contenedor, pocos E2E). Testear comportamiento, no implementación.

## 3. Patrones de diseño (cuándo usarlos)

| Problema | Patrón |
|---|---|
| Acceso a datos desacoplado | Repository |
| Transacción que abarca varios repositorios | Unit of Work |
| Múltiples algoritmos intercambiables | Strategy |
| Creación compleja de objetos | Factory / Builder |
| Integrar API externa o legado | Adapter / Anti-Corruption Layer |
| Añadir comportamiento transversal (log, caché, auth) | Decorator / Middleware / Interceptor |
| Reaccionar a cambios de estado sin acoplar | Observer / Domain Events |
| Encapsular una operación (undo, colas) | Command |
| Simplificar subsistema complejo | Facade |
| Máquinas de estados (pedido, pago) | State |

Regla: el patrón debe resolver un dolor concreto del código; nombrarlo no es un objetivo.

Patrones arquitectónicos: **CQRS** (separar lecturas de escrituras cuando los modelos divergen), **Event Sourcing** (solo si se necesita auditoría/historial completo), **Saga** (transacciones distribuidas con compensación), **Outbox** (publicar eventos de forma atómica con el cambio en BD), **Circuit Breaker / Retry con backoff / Timeout** para dependencias externas.

## 4. Persistencia

- **Elegir por patrón de acceso**, no por moda:
  - Relacional (PostgreSQL/MySQL): integridad, transacciones, joins, reportes. Opción por defecto.
  - Documentos (MongoDB): agregados autocontenidos, esquema flexible, lecturas por documento.
  - Clave-valor/caché (Redis): sesiones, caché, rate limiting, colas ligeras.
  - Búsqueda (Elasticsearch/OpenSearch): texto completo, facetas.
  - Columnar/analítico: reporting pesado fuera de la BD transaccional.
- **Modelado**: normalizar por defecto; desnormalizar con medición. En documentos, embeber lo que se lee junto y tiene ciclo de vida común; referenciar lo demás.
- **Índices**: crear según consultas reales (`EXPLAIN`/`explain()`); índices compuestos con el orden correcto (igualdad → rango → orden); evitar sobreindexar (penaliza escrituras).
- **N+1**: detectar y resolver con joins/fetch/`$lookup`/carga por lotes.
- **Migraciones**: versionadas, idempotentes, compatibles hacia atrás. Patrón *expand/contract* para cambios sin downtime (añadir → migrar datos → cambiar código → eliminar).
- **Transacciones**: cortas; definir nivel de aislamiento conscientemente; idempotencia en operaciones reintentables (claves de idempotencia).
- **Concurrencia**: bloqueo optimista (versión/ETag) por defecto; pesimista solo para contención alta y real.
- **Borrado**: soft delete solo si hay requisito de negocio; considerar retención y cumplimiento (datos personales).
- **Backups y recuperación**: definir RPO/RTO y probar restauraciones.
- ORM/ODM: útil, pero conocer el SQL/consulta que genera; usar proyecciones y paginación; no exponer entidades directamente en la API.

## 5. Escalabilidad y rendimiento

Orden recomendado (de menor a mayor costo):

1. **Medir primero**: métricas, trazas, perfiles. No optimizar sin datos (p50/p95/p99, throughput, errores).
2. **Optimizar consultas e índices**, evitar N+1, paginar (preferir *cursor/keyset* sobre `OFFSET` en tablas grandes).
3. **Caché**: en capas (HTTP/CDN → aplicación → BD). Definir estrategia de invalidación (TTL, write-through, cache-aside) y proteger contra *cache stampede*.
4. **Servicios sin estado** (stateless): sesión en Redis/JWT, archivos en almacenamiento de objetos; permite escalar horizontalmente tras un balanceador.
5. **Trabajo asíncrono**: mover lo lento/no crítico a colas (RabbitMQ, SQS, Kafka, BullMQ). Consumidores idempotentes, reintentos con backoff, *dead-letter queue*.
6. **Réplicas de lectura** y separación lectura/escritura (con conciencia de la consistencia eventual).
7. **Particionado/sharding**: último recurso; elegir clave de partición que distribuya carga y evite *hot spots*.
8. **Microservicios**: solo cuando hay límites de dominio claros, equipos independientes y necesidad real de escalado/despliegue separado. Costo: red, consistencia, observabilidad, operación.

Teorema CAP/PACELC: declarar qué se sacrifica (consistencia vs disponibilidad vs latencia) por caso de uso. Diseñar para fallos: timeouts, reintentos acotados, circuit breakers, degradación elegante, límites de tasa (rate limiting), backpressure.

## 6. Diseño de APIs

- REST: recursos en sustantivos, verbos HTTP correctos, códigos de estado precisos, idempotencia de PUT/DELETE. GraphQL/gRPC cuando aporten (agregación de clientes / comunicación interna de alto rendimiento).
- Versionar (`/v1` o cabeceras) y mantener compatibilidad; deprecar con aviso.
- Contratos explícitos (OpenAPI), DTOs de entrada/salida separados del modelo de persistencia.
- Errores consistentes (p. ej. RFC 7807 Problem Details); paginación, filtrado y ordenación estandarizados.
- Validar toda entrada en el borde; limitar tamaños; aplicar rate limiting.

## 7. Seguridad y operación

- Autenticación/autorización (OAuth2/OIDC, JWT con expiración corta, RBAC/ABAC); principio de mínimo privilegio.
- Secretos fuera del código (variables de entorno/gestor de secretos). Nunca en el repositorio.
- Protección contra OWASP Top 10: inyección (consultas parametrizadas), XSS, CSRF, SSRF, deserialización insegura, control de acceso roto.
- Cifrado en tránsito (TLS) y en reposo para datos sensibles; no registrar datos personales ni credenciales en logs.
- **Observabilidad**: logs estructurados con *correlation id*, métricas (RED/USE), trazas distribuidas (OpenTelemetry), alertas basadas en SLOs, health checks (liveness/readiness).
- **Configuración 12-factor**, contenedores reproducibles, CI/CD con tests, migraciones automáticas controladas y despliegues graduales (canary/blue-green) con rollback.

## Formato de la respuesta

Al diseñar o revisar, entregar:

1. **Resumen de contexto y supuestos** (2–4 líneas).
2. **Recomendación** concreta (arquitectura, modelo de datos, patrón) con diagrama simple (texto/Mermaid) si ayuda.
3. **Trade-offs y alternativas descartadas.**
4. **Riesgos** y cómo mitigarlos.
5. **Siguiente paso incremental** (qué hacer primero).

Al revisar código, priorizar por impacto: correctitud y seguridad → rendimiento/escalabilidad → mantenibilidad → estilo. Señalar el problema, por qué importa y la corrección propuesta con código. No imponer patrones por gusto; si el código ya es simple y correcto, decirlo.