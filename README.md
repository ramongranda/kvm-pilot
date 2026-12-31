# KVM Pilot

Cliente independiente de escritorio para GL.iNet KVM en Ubuntu. Rust, GTK 4, libadwaita, Tokio y WebKitGTK. Sin afiliación con GL.iNet. Licencia MIT.

## Instalación en Ubuntu 26.04

Con Rust estable (probado con 1.91.1) y Cargo disponibles, ejecuta desde el repositorio:

```sh
sudo apt install build-essential pkg-config libssl-dev libadwaita-1-dev libwebkitgtk-6.0-dev gstreamer1.0-plugins-bad gstreamer1.0-nice gstreamer1.0-libav
./install.sh
```

El instalador escribe el ejecutable en ~/.local/bin y el acceso de escritorio en ~/.local/share/applications. El acceso usa Cairo para reducir la memoria del selector. Ejecuta directamente el binario para usar el renderizador predeterminado de GTK. El visor se crea al conectar.

Autoriza tus VPN y crea **~/.config/kvm-pilot/hosts.toml** con las IPv4 del KVM. Sustituye estos ejemplos y elimina las rutas que no uses.

```toml
NetBird = "192.0.2.1"
Tailscale = "192.0.2.2"
ZeroTier = "192.0.2.3"
```

Si tienes la versión Python se importa hosts.json una vez y se conserva choice.json. No incluyas estos archivos en el repositorio.

## Perfiles

El botón superior izquierdo despliega **Conexiones y perfiles** sobre el visor. Pulsa de nuevo el botón, haz clic fuera del panel o pulsa Esc para ocultarlo. Abrir y cerrar el panel conserva la sesión. Al entrar en pantalla completa se oculta automáticamente.

**Perfiles → Nuevo perfil** copia los ajustes actuales. Escribe un nombre distinto y ajusta las direcciones, la conexión preferida, el inicio automático, la apariencia, el modo de ventana y el zoom (50–200 %). **Guardar y activar** vuelve al selector y mide las rutas. Cambiar de perfil cierra la sesión del visor. Todos los perfiles usan la misma lista de nombres de VPN.

**Perfiles → Historial del perfil** permite revisar y restaurar configuraciones anteriores. Se conserva cada combinación distinta, incluida la anterior a una restauración. El historial es local y no incluye contraseñas, cookies, certificados aceptados ni ajustes internos del dispositivo.

En el primer cambio se crea `~/.config/kvm-pilot/profiles.json` con permisos de propietario. A partir de entonces ese archivo prevalece sobre los archivos iniciales. Contiene las IP y su historial. Mantenlo fuera del repositorio.

## Idioma / Language

En la parte inferior del menú lateral pulsa **ES** o **EN**, elige **Sistema**, **Español** o **English** y guarda. La elección se aplica al volver a abrir Pilot y es común a todos los perfiles. El modo Sistema sigue el idioma del escritorio y usa inglés si el idioma no está disponible. El dispositivo remoto gestiona su propio idioma.

Select **ES** or **EN** at the bottom of the sidebar, choose **System**, **Español** or **English**, then save and reopen Pilot. The setting applies to all profiles.

## Uso

En la parte inferior del menú lateral, **Ayuda** reúne las instrucciones y los atajos sin conexión. **Acerca de** muestra la versión instalada, el autor y la licencia. Puedes abrir ambas ventanas sin cerrar el visor.

- Selecciona una VPN para intentar iniciar su servicio systemd y comprobar la portada del KVM. La aplicación no instala VPN ni administra cuentas. Las rutas IP dependen del sistema operativo.
- **Automática** compara en paralelo las rutas disponibles. Al abrir el visor da prioridad a la última ruta disponible con «Recordar sesión». Si ninguna responde con sesión guardada, usa la mejor ruta disponible. Prioriza el número de éxitos y después la mediana de hasta tres peticiones HTTPS. Un primer timeout descarta la ruta en esa ronda.
- El perfil recuerda la última ruta elegida que respondió. **Conectar al iniciar** permite abrirla al arrancar. **Cambiar conexión** permite cambiar de ruta, volver al inicio u olvidar la preferencia.
- La consola se abre dentro de KVM Pilot con WebKitGTK. La cabecera permite minimizar, maximizar y restaurar la ventana. **F11** entra y sale de pantalla completa sin cabecera ni barra de estado. Para salir con el ratón, lleva el puntero al borde superior y pulsa el icono de la esquina superior izquierda. El botón se oculta al bajar el puntero. El control de pantalla completa de GL-KVM amplía solo el contenido del visor. Cada control restaura su propia vista. La barra de estado inferior permanece oculta mientras cualquiera de los dos modos esté activo.
- Si WebKitGTK no admite WebRTC, selecciona el modo H.264 directo por WebSocket en el KVM si tu firmware lo ofrece. El acceso de escritorio usa libav para H.264 por compatibilidad con equipos de doble GPU. Esto puede aumentar el uso de CPU. Ejecuta el binario directamente para usar la selección de GStreamer del sistema.
- Durante la sesión integrada se mide la portada cada diez segundos. Tras un fallo se intenta recuperar la ruta en la ronda siguiente. En modo automático se vuelven a comparar las rutas. Recuperar la página puede requerir autenticarse otra vez. El monitor no detecta un vídeo congelado si la web responde.
- El selector mide las rutas al abrirse. El botón de actualización repite la medición sin iniciar sesión. **Diagnóstico IA** envía solo las series de tiempos y recuentos a Ollama en 127.0.0.1:11434 mediante curl. Es opcional y requiere el modelo qwen2.5:3b. No analiza imágenes ni realiza acciones.

## Movimiento automático del ratón remoto

Con una sesión abierta, selecciona el modo de ratón absoluto en el GL-KVM. Abre el icono del ratón en la cabecera de KVM Pilot, escoge los ajustes y pulsa **Guardar e iniciar**. Al iniciar, el menú se cierra y la cabecera muestra una cuenta atrás que se actualiza cada segundo. El tiempo sigue corriendo durante las pausas por intervención manual. La aplicación recuerda los valores en el perfil y su historial. Cada sesión comienza con el movimiento desactivado.

- **Mínimo** alterna entre dos posiciones separadas por dos píxeles del visor. Usa como referencia la última posición manual dentro de la imagen desde la activación o, si todavía no la hay, el centro. El primer movimiento puede desplazar el puntero al centro.
- **Recorrido** sigue ocho posiciones de una elipse en la zona central, una por intervalo.
- El intervalo es de 5 a 300 segundos y la duración de 1 a 480 minutos. La entrada manual en el visor reinicia la espera. La duración incluye las pausas.
- El icono se ilumina en turquesa durante el movimiento y muestra el símbolo de pausa cuando intervienes. Pulsa el icono y elige **Detener** o **Ctrl + Mayús + M** dentro de la ventana, incluso a pantalla completa. El cambio de ruta o perfil, la pérdida de conexión detectada y el cierre del visor detienen el movimiento. El límite de tiempo detiene el movimiento y mantiene la sesión abierta.

El control envía solo eventos de movimiento al área de vídeo de la consola web del GL-KVM. No genera clics ni teclas, no mueve el cursor de Ubuntu y no cambia el interruptor Mouse Jiggle del dispositivo. Si ese interruptor está activo, sigue funcionando de forma independiente. La compatibilidad depende de la estructura del visor del firmware y del modo absoluto. El indicador refleja el estado del temporizador local, sin confirmación del ordenador remoto.

## Seguridad

Las sondas leen hasta 8 KiB de la portada sin cookies ni credenciales y sin validar el certificado. El título GLKVM permite detectar el servicio pero no demuestra su identidad. Por defecto el visor usa una sesión efímera independiente y acepta automáticamente los certificados válidos. Si hay un error TLS, contrasta la huella SHA-256 con una referencia de confianza antes de continuar.

- **Solo esta sesión** permite entrar una vez sin guardar la excepción en disco.
- **Aceptar y recordar** guarda la huella y los errores autorizados en profiles.json para esa IP y ese perfil. El visor vuelve a preguntar si cambia el certificado con errores o aparece un fallo adicional. No se guardan excepciones para certificados revocados, algoritmos inseguros o errores genéricos.
- **Perfiles → Certificados → Olvidar certificados** borra las excepciones del perfil activo y cierra su visor. El historial de preferencias no restaura la confianza eliminada.

Cada IP se confirma de forma independiente, aunque varias rutas lleven al mismo equipo. Recordar una excepción no renueva el certificado del dispositivo ni guarda la contraseña.

## Acceso rápido en Ubuntu

1. Conecta a una ruta y abre **Perfiles → Acceso rápido** desde el visor. Si el KVM usa un certificado propio, comprueba su huella y selecciona **Aceptar y recordar** antes de configurar el acceso.
2. Elige una o ambas opciones. Vienen desactivadas. Las rutas del mismo KVM comparten la contraseña dentro del perfil. Las sesiones siguen separadas por IP. **Guardar y reconectar** vuelve a conectar con el modo elegido. Al guardar se reconecta a la misma IP y se conserva la preferencia de conexión para el siguiente inicio.
3. Completa el inicio de sesión. Si el KVM pide un segundo factor, introduce el código de Microsoft Authenticator o del autenticador vinculado. La app no guarda la semilla ni genera códigos.

**Compartir contraseña entre rutas del KVM** usa el llavero de GNOME. Una contraseña guardada en una sola ruta sirve también para las demás direcciones verificadas del perfil con la misma huella TLS. Si existen varias credenciales antiguas para la misma huella, guarda la que quieras compartir desde su ruta para unificarlas. Requiere un llavero desbloqueado. El visor comprueba la IP HTTPS y la huella guardada, y solo rellena un campo de contraseña reconocido y vacío. No envía el formulario. Si no reconoce la página, inicia sesión manualmente.

Para reanudar al abrir Pilot, activa **Conectar al iniciar** y **Recordar sesión** en la ruta elegida. Cierra la ventana de Pilot sin cerrar sesión en el KVM. Si quieres usar siempre una IP, selecciona su VPN en lugar del modo automático.

**Recordar sesión** conserva cookies persistentes y datos de WebKit en una carpeta privada bajo `~/.config/kvm-pilot/sessions/`. Estos datos pueden dar acceso al dispositivo y quedan en disco fuera del llavero. Actívalo solo en un equipo de confianza. El KVM puede caducar la sesión o emitir cookies que no sobreviven al cierre. Salir al inicio de Pilot no cierra la sesión en el dispositivo.

Desmarcar la contraseña y guardar la elimina del llavero para todas las rutas del mismo KVM en el perfil. **Olvidar sesión** elimina únicamente los datos locales de la IP indicada. Para revocar la sesión en el servidor, cierra sesión en el propio KVM. Si cambia un certificado con errores y tenías una sesión persistente, olvida el acceso antes de verificar la nueva huella. Las preferencias de acceso se mantienen fuera del historial de perfiles.

## Hoja de ruta

[Plan de KVM Pilot Auth](plans/kvm-pilot-auth.md) para aprobar solicitudes desde Android y evaluar iOS más adelante. Función pendiente de desarrollo.

## Verificación

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
cargo test --locked -- --ignored  # requiere escritorio gráfico
cargo run --release -- --check
```

La última orden usa las rutas configuradas y devuelve 0 si al menos una responde, 1 si ninguna responde y 2 ante un error de configuración. No comprueba una sesión de vídeo autenticada.
