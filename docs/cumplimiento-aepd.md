# Cumplimiento AEPD/RGPD — tablero

**Fecha:** Marzo 2026
**Producto:** tablero v1.0
**Autor:** krtffl

---

## 1. Resumen ejecutivo

tablero es una herramienta de analítica web diseñada desde cero para cumplir con el Reglamento General de Protección de Datos (RGPD) y las directrices de la Agencia Española de Protección de Datos (AEPD). No utiliza cookies, no almacena datos personales, y no requiere banner de consentimiento.

---

## 2. Principios de privacidad

### 2.1 Sin cookies

tablero no establece ninguna cookie en el navegador del visitante. El snippet de seguimiento (`tablero.js`) utiliza exclusivamente `navigator.sendBeacon()` o `XMLHttpRequest` para enviar eventos al servidor. No se usa `localStorage`, `sessionStorage`, ni ningún otro mecanismo de almacenamiento del lado del cliente.

### 2.2 Sin datos personales almacenados

Los siguientes datos **nunca** se almacenan:

- Direcciones IP
- User-Agent completo
- Identificadores de dispositivo
- Datos de geolocalización precisa (coordenadas)
- Nombres, correos electrónicos u otros datos identificativos

### 2.3 Hashing irreversible

Para reconstruir sesiones (agrupar las páginas visitadas por un mismo visitante), tablero genera un hash SHA-256 a partir de:

```
SHA-256(sal_diaria + IP + User-Agent) → visitor_hash (64 caracteres hex)
```

**Propiedades del hash:**

- **Irreversible:** SHA-256 es una función hash criptográfica de un solo sentido. No es posible recuperar la IP o el User-Agent original a partir del hash.
- **No vinculable entre días:** La sal (salt) rota cada 24 horas (configurable). Un mismo visitante genera un hash completamente diferente cada día, impidiendo el seguimiento a largo plazo.
- **Sin tabla de búsqueda inversa:** tablero no mantiene ninguna correspondencia entre hashes y datos originales. Una vez calculado el hash, los datos originales (IP, User-Agent) se descartan inmediatamente de la memoria.

### 2.4 Rotación de sal

- Se genera automáticamente una nueva sal aleatoria de 32 bytes (256 bits) cada 24 horas a las 00:00 UTC.
- Las sales anteriores se retienen durante 7 días para procesar eventos en tránsito y luego se eliminan permanentemente.
- La rotación de sal es automática y no requiere intervención manual.

---

## 3. Datos recopilados

### 3.1 Datos almacenados por evento

| Dato | Ejemplo | ¿Dato personal? | Justificación |
|------|---------|:----------------:|---------------|
| `visitor_hash` | `a3f2b8c1...` (64 hex) | No | Hash irreversible, rotación diaria |
| `session_hash` | `7d4e9a2f...` (64 hex) | No | Derivado del visitor_hash |
| `url_path` | `/productos/zapatos` | No | Ruta sin parámetros identificativos |
| `referrer_source` | `google` | No | Solo el dominio, no la URL completa |
| `country_code` | `ES` | No | Solo código de país (2 letras) |
| `browser` | `Chrome` | No | Solo nombre del navegador |
| `device_type` | `Desktop` | No | Categoría genérica (3 opciones) |
| `utm_source` | `twitter` | No | Parámetros de campaña marketing |
| `timestamp` | `2026-03-20T14:00:00Z` | No | Momento del evento |

### 3.2 Datos NO almacenados

| Dato | Tratamiento |
|------|-------------|
| Dirección IP | Se lee de la cabecera HTTP, se usa solo para calcular el hash, se descarta inmediatamente |
| User-Agent completo | Se lee, se usa para hash y clasificación de dispositivo, se descarta |
| Parámetros de URL (excepto UTM) | Se eliminan antes del almacenamiento (`strip_query_params = true`) |
| Resolución de pantalla exacta | Solo se usa para clasificar en Desktop/Tablet/Mobile |

---

## 4. Base legal (Art. 6 RGPD)

### 4.1 Interés legítimo (Art. 6.1.f)

tablero se ampara en el **interés legítimo** del responsable del tratamiento para obtener estadísticas agregadas de uso de su sitio web. Esta base legal es aplicable porque:

1. **No se procesan datos personales:** Los hashes irreversibles con rotación diaria no constituyen datos personales según la interpretación de la AEPD (Informe 0327/2019 sobre técnicas de anonimización).
2. **No se realiza seguimiento entre sitios:** Cada sitio web tiene hashes independientes.
3. **No se realiza perfilado:** No se construyen perfiles de usuario ni se realizan decisiones automatizadas.
4. **No se comparten datos con terceros:** Todos los datos se almacenan en la infraestructura del operador.

### 4.2 Exención de cookies (Art. 22.2 LSSI)

Al no utilizar cookies ni ningún mecanismo de almacenamiento en el terminal del usuario, tablero está **exento** de las obligaciones de la Ley 34/2002, de 11 de julio, de servicios de la sociedad de la información (LSSI). No se requiere:

- Banner de consentimiento de cookies
- Política de cookies
- Registro en la lista de tratamientos por uso de cookies

---

## 5. Responsabilidades del operador (autoalojamiento)

Los operadores que autoalojan tablero son **responsables del tratamiento** según el Art. 4.7 del RGPD. Deben:

### 5.1 Obligaciones

1. **Evaluar la necesidad de notificación a la AEPD:** Aunque tablero no almacena datos personales, el procesamiento de direcciones IP (incluso para hashing inmediato) podría considerarse un tratamiento temporal. Consulte con su DPO.

2. **Incluir tablero en el Registro de Actividades de Tratamiento** (Art. 30 RGPD) si determina que el hashing de IP constituye tratamiento.

3. **Informar a los visitantes:** Incluir una mención en la política de privacidad del sitio web indicando que se utilizan estadísticas de uso anónimas sin cookies.

4. **Configurar la retención de datos:** tablero permite configurar el periodo de retención en `tablero.toml`. Se recomienda no exceder 12 meses.

5. **Mantener la seguridad:** Proteger el acceso al servidor de tablero con HTTPS, contraseñas seguras, y actualizaciones periódicas.

### 5.2 Modelo de texto para política de privacidad

> **Analítica web**
>
> Este sitio web utiliza tablero, un sistema de analítica web respetuoso con la privacidad. No utilizamos cookies ni almacenamos datos personales. Las estadísticas de uso se generan mediante identificadores anónimos e irreversibles que rotan diariamente, impidiendo el seguimiento a largo plazo. Todos los datos se procesan en nuestros propios servidores dentro de la Unión Europea. Para más información, visite [tablero.es].

---

## 6. Análisis de riesgos

| Riesgo | Probabilidad | Impacto | Mitigación |
|--------|:------------:|:-------:|------------|
| Reidentificación mediante hash | Muy baja | Medio | Salt de 256 bits + rotación diaria hace el ataque de fuerza bruta inviable |
| Correlación temporal de sesiones | Baja | Bajo | Sesiones limitadas a 30 min inactividad, no vinculables entre días |
| Acceso no autorizado a DuckDB | Baja | Medio | Autenticación por sesión, bind a localhost por defecto |
| Retención excesiva de datos | Media | Bajo | Configurable en `tablero.toml`, documentado |

---

## 7. Comparativa con Google Analytics

| Aspecto | Google Analytics | tablero |
|---------|:----------------:|:-------:|
| Cookies | Si (varios) | No |
| IP almacenada | Si (anonimizada parcialmente) | No (hash irreversible) |
| Datos a terceros | Si (Google) | No |
| Requiere banner de consentimiento | Si | No |
| Servidor en la UE | No garantizado | Si (autoalojado) |
| Cumple RGPD sin consentimiento | No | Si |
| Coste | Gratis (datos como pago) | Gratis/9-49 EUR/mes |

---

## 8. Contacto

Para consultas sobre privacidad y protección de datos relacionadas con tablero, contacte con el desarrollador a través del repositorio del proyecto.

---

*Este documento es orientativo y no constituye asesoramiento legal. Se recomienda consultar con un profesional especializado en protección de datos para evaluar las obligaciones específicas de su organización.*
