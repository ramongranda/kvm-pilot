# KVM Pilot Auth · aprobación desde el móvil

**Estado** — Propuesta pendiente de validación. Android primero. iOS como posible segunda plataforma. Sin cambios en el acceso actual.

## Experiencia prevista

1. Desde **Perfiles → Acceso rápido**, el usuario vincula su teléfono escaneando un QR temporal y compara en ambas pantallas los datos de vinculación. Puede revocar el vínculo desde cualquiera de los dos equipos.
2. Cuando el KVM solicita un segundo factor, Pilot ofrece **Pedir aprobación**. El móvil muestra equipo solicitante, nombre del KVM, dirección, hora y pide introducir el número mostrado en el escritorio.
3. El usuario se autentica localmente para cada aprobación o rechaza la solicitud. Si el KVM admite códigos temporales TOTP, la app móvil genera un único código y lo envía por el canal vinculado. El visor lo introduce en el desafío pendiente y comprueba el resultado del KVM antes de indicar éxito.
4. Si el móvil está desconectado, el usuario rechaza, cambia la ruta o caduca la solicitud, Pilot cancela la operación y deja disponible la entrada manual. Sin reintentos automáticos.

**Dos altas distintas.** El QR de Pilot vincula equipos. Para generar TOTP, el teléfono también debe recibir la semilla del emisor mediante un alta admitida por el KVM. No se presupone que Microsoft Authenticator permita exportarla. Antes de cambiar el alta, verificar recuperación y mantener un método funcional. Si el dispositivo exige reemplazar el factor, pedir autorización expresa y probar primero en un equipo de ensayo.

## Entregas y criterios de aceptación

Cada fila corresponde a una entrega independiente. Las fases 3 y 4 pueden avanzar en paralelo tras la 2.

| Fase | Depende de | Trabajo y verificación | Cómo revertir |
|---|---|---|---|
| 1. Viabilidad | — | Identificar modelo, firmware y emisor del desafío (KVM local o cuenta externa). Comprobar alta, recuperación y tipo de factor con datos de prueba. Verificar que el móvil alcanza al escritorio en cada VPN, incluidas las reglas entre clientes. Documentar la decisión. Si el emisor no permite un segundo cliente o un alta recuperable, detener la automatización y mantener el flujo manual. | Descartar el entorno de prueba. |
| 2. Contrato común | 1 | Definir mensajes versionados de vinculación, solicitud, respuesta, cancelación y revocación. Probar con dos clientes simulados y datos ficticios. Exigir que ambos rechacen solicitudes caducadas, repetidas o de equipos desconocidos. Revisar el diseño de seguridad antes de usar secretos. | Retirar el contrato experimental. |
| 3. Android | 2 | Prototipo nativo en Kotlin con QR, identidad protegida por Android Keystore, desbloqueo local, aprobación, rechazo y revocación. Probar en teléfono físico con la app abierta, pantalla bloqueada y red interrumpida. Verificar que la semilla no aparece en registros ni copias de seguridad. | Revocar el teléfono de pruebas y eliminar los datos de ensayo. |
| 4. Ubuntu | 2 | Añadir una opción desactivada por defecto en el panel de acceso. Integrar con src/access.rs y src/view.rs. Mantener el tratamiento del segundo factor separado de src/login.js. Probar en WebKit simulado que solo se completa el campo esperado y que navegar, cambiar de perfil, certificado o IP cancela la solicitud. | Desactivar la opción y conservar la entrada manual. |
| 5. Integración | 3 y 4 | Probar aprobación y rechazo en LAN, NetBird, Tailscale y ZeroTier con una instancia de ensayo. Verificar pérdida del móvil, cierre del visor, doble respuesta y recuperación manual. Medir entrega en segundo plano con ahorro de batería. Publicar las limitaciones antes de habilitar la función. | Revocar vínculos y desactivar el canal móvil. |
| 6. iOS opcional | 5 | Reutilizar contrato y casos de prueba. Evaluar cliente Swift, Keychain y autenticación local. Validar en un iPhone físico qué funciona con la app cerrada y sin servicios externos. Decidir si se publica según los resultados. | Mantener solo Android. |

## Límites de seguridad y alojamiento

- Comunicación directa por LAN o VPN, sin puertos públicos ni servicios de terceros obligatorios. Primera prueba con la app móvil abierta. Evaluar después avisos en segundo plano. Si la entrega directa falla, ofrecer abrir la app o escanear un QR de solicitud. Cualquier servicio externo de notificaciones requerirá una decisión aparte.
- Utilizar bibliotecas mantenidas para transporte cifrado y autenticación mutua. QR de vinculación de un solo uso, con caducidad y confirmación de ambos extremos. Nunca incluir la contraseña del KVM ni la semilla TOTP en ese QR.
- Guardar en el móvil los destinos y huellas verificados al vincular. Rechazar cualquier destino desconocido aunque coincida el nombre. Confirmar las rutas adicionales por separado.
- Vincular cada solicitud a un identificador aleatorio, equipo, perfil, origen HTTPS, huella y sesión concreta del visor. Una sola solicitud pendiente, con caducidad propuesta de 60 segundos. Limitar solicitudes repetidas y rechazar respuestas tardías. Volver a comprobar el destino antes del relleno.
- Pilot no persiste el código ni recibe la semilla. El código temporal pasa por el escritorio y puede ser utilizado durante su vigencia si este está comprometido. No mostrarlo en notificaciones, registros ni portapapeles. Revocar el vínculo no invalida una semilla expuesta. En caso de pérdida del teléfono, seguir también el procedimiento de recuperación del emisor.

Referencias para el diseño del cliente y sus pruebas — [TOTP, RFC 6238](https://www.rfc-editor.org/rfc/rfc6238.html), [Android Keystore](https://developer.android.com/privacy-and-security/keystore) y [Apple Keychain](https://developer.apple.com/documentation/security/keychain-services).

## Comprobaciones al implementar

En el escritorio, ejecutar con datos ficticios y una sesión gráfica de pruebas.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
GSK_RENDERER=cairo cargo test --locked selector_and_menu -- --ignored
```

Al crear el proyecto Android, incluir Gradle Wrapper y ejecutar `./gradlew test lint connectedAndroidTest` con un dispositivo de ensayo. Registrar aquí resultados, dependencias y decisiones antes de avanzar de fase. Ninguna prueba requiere publicar datos de acceso.
